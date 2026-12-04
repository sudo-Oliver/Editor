//! The add-ons view: search, what is installed and what the catalog offers; a
//! page per add-on with its README and permissions; consent before an add-on
//! first runs; and an uninstall that can take its data and secrets too. The
//! catalog is asked only while this view shows, and nothing installs or
//! updates without the user.

use std::path::PathBuf;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, ExternalPaths, Focusable, FontWeight, PathPromptOptions, SharedString, Subscription, Task, Window, div, prelude::*,
    px, svg,
};

use super::{CatalogState, LeftPanel, Workspace};
use crate::{
    addons::{self, Installed},
    editor_view::EditorView,
    markdown::{self, Block},
    markdown_view::{self, Look},
    marketplace::{self, CatalogEntry},
    theme,
};

/// The search field at the top of the view.
pub(super) struct AddonSearch {
    view: Entity<EditorView>,
    _observer: Subscription,
}

/// The page of one add-on, installed or only in the catalog.
pub(super) struct AddonDetails {
    id: String,
    readme: Vec<Block>,
    /// Why there is no README yet: it loads, or could not.
    readme_note: Option<String>,
    size: Option<u64>,
    _task: Option<Task<()>>,
}

fn parse(text: &str) -> Vec<Block> {
    markdown::parse(text).into_iter().map(|(_, block)| block).collect()
}

fn muted(text: impl Into<SharedString>) -> gpui::Div {
    div().flex_none().text_color(theme::color(theme::palette().ui_muted)).child(text.into())
}

fn heading(text: impl Into<SharedString>) -> gpui::Div {
    div().flex_none().pt(px(4.)).font_weight(FontWeight::SEMIBOLD).child(text.into())
}

fn chip(text: impl Into<SharedString>, color: u32) -> gpui::Div {
    div().flex_none().px(px(6.)).rounded(px(4.)).text_size(px(11.)).bg(theme::color(color)).child(text.into())
}

/// The add-on's own icon, or the puzzle piece.
fn addon_icon(path: Option<PathBuf>, size: f32) -> impl IntoElement {
    let path: SharedString = path.map_or_else(|| "icons/addon.svg".to_string(), |icon| icon.display().to_string()).into();
    svg().path(path).size(px(size)).flex_none().text_color(theme::color(theme::palette().ui_text))
}

impl Workspace {
    // State

    pub(super) fn ensure_addon_search(&mut self, cx: &mut Context<Self>) {
        if self.addon_search.is_some() {
            return;
        }
        let view = cx.new(|cx| {
            let mut view = EditorView::new("", None, cx);
            view.set_plain();
            view
        });
        let _observer = cx.observe(&view, |_, _, cx| cx.notify());
        self.addon_search = Some(AddonSearch { view, _observer });
    }

    fn addon_query(&self, cx: &App) -> String {
        self.addon_search.as_ref().map(|search| search.view.read(cx).state.buffer().to_string().trim().to_lowercase()).unwrap_or_default()
    }

    /// The catalog entry newer than what is installed under this id.
    fn addon_update(&self, id: &str) -> Option<CatalogEntry> {
        let CatalogState::Ready(catalog) = &self.catalog else {
            return None;
        };
        let installed = self.installed_addons.iter().find(|add_on| add_on.manifest.id == id)?;
        catalog.iter().find(|entry| entry.id == id && entry.fits_this_editor() && marketplace::is_newer(&entry.version, &installed.manifest.version)).cloned()
    }

    // Turning on, consent and uninstalling

    /// Turning on asks first, once for each set of permissions.
    pub(super) fn request_addon_enabled(&mut self, add_on: &Installed, enabled: bool, cx: &mut Context<Self>) {
        let granted = addons::data_directory(&add_on.manifest.id).is_some_and(|data| addons::granted_in(&data, &add_on.manifest));
        if enabled && !granted {
            self.addon_consent = Some(add_on.clone());
            cx.notify();
            return;
        }
        self.set_addon_enabled(add_on, enabled, cx);
    }

    fn confirm_addon_consent(&mut self, cx: &mut Context<Self>) {
        let Some(add_on) = self.addon_consent.take() else {
            return;
        };
        if let Some(data) = addons::data_directory(&add_on.manifest.id)
            && let Err(error) = addons::grant_in(&data, &add_on.manifest)
        {
            return self.set_status(error, cx);
        }
        self.set_addon_enabled(&add_on, true, cx);
    }

    /// Ends the program before its folder changes, which Windows needs, as it
    /// cannot replace a program that runs.
    pub(super) fn stop_addon(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(index) = self.addon_panels.iter().position(|entry| entry.panel.read(cx).add_on.manifest.id == id) else {
            return;
        };
        let entry = self.addon_panels.remove(index);
        entry.panel.update(cx, |panel, _| panel.shut_down());
        self.end_proposals_of(&entry.panel, cx);
        self.compile_waiters.retain(|(panel, _)| panel != &entry.panel);
        if matches!(self.left_panel, LeftPanel::Addon(_)) {
            self.left_panel = LeftPanel::Addons;
        }
    }

    fn confirm_addon_uninstall(&mut self, cx: &mut Context<Self>) {
        let Some((add_on, data)) = self.addon_uninstall.take() else {
            return;
        };
        self.stop_addon(&add_on.manifest.id, cx);
        self.addon_details = None;
        let name = add_on.manifest.name.clone();
        // The keychain can take a moment, so it happens off the main thread.
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { addons::remove(&add_on, data) }).await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(()) => this.set_status(format!("Uninstalled {name}."), cx),
                    Err(error) => this.set_status(error, cx),
                }
                this.reload_addons(cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    // Installing

    /// A folder or a `.tar.gz` package, from the file dialog.
    pub(super) fn prompt_install_addon(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions { files: true, directories: true, multiple: false, prompt: Some("Install".into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            if let Some(source) = paths.into_iter().next() {
                this.update(cx, |this, cx| this.install_addon_path(source, cx)).ok();
            }
        })
        .detach();
    }

    /// Installs, turned off, then shows its page and asks to turn it on.
    fn install_addon_path(&mut self, source: PathBuf, cx: &mut Context<Self>) {
        let Some(directory) = addons::default_directory() else {
            return self.set_status("The add-on folder is unknown, because HOME is not set.", cx);
        };
        if let Ok(manifest) = addons::read_manifest(&source) {
            self.stop_addon(&manifest.id, cx);
        }
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { if source.is_file() { addons::install_package(&source, &directory) } else { addons::install_from(&source, &directory) } })
                .await;
            this.update(cx, |this, cx| {
                this.reload_addons(cx);
                match result {
                    Ok(manifest) => this.installed_now(&manifest.id, cx),
                    Err(error) => this.set_status(error, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// After an install or update: its page, and consent if it is off.
    pub(super) fn installed_now(&mut self, id: &str, cx: &mut Context<Self>) {
        self.open_addon_details(id.to_string(), cx);
        if let Some(add_on) = self.installed_addons.iter().find(|add_on| add_on.manifest.id == id).cloned()
            && !add_on.enabled
            && addons::needs_newer_editor(&add_on.manifest).is_none()
        {
            self.request_addon_enabled(&add_on, true, cx);
        }
    }

    // The page of one add-on

    fn open_addon_details(&mut self, id: String, cx: &mut Context<Self>) {
        let installed = self.installed_addons.iter().find(|add_on| add_on.manifest.id == id).cloned();
        let readme_url = match &self.catalog {
            CatalogState::Ready(entries) => entries.iter().find(|entry| entry.id == id).and_then(|entry| entry.readme_url.clone()),
            _ => None,
        };
        let mut details = AddonDetails { id: id.clone(), readme: Vec::new(), readme_note: None, size: None, _task: None };
        if let Some(add_on) = &installed {
            details.readme = add_on.readme().map(|text| parse(&text)).unwrap_or_default();
            details.size = Some(add_on.size());
        } else if let Some(url) = readme_url {
            details.readme_note = Some("Loading the README…".to_string());
            details._task = Some(cx.spawn(async move |this, cx| {
                let result = cx.background_spawn(async move { marketplace::fetch_text(&url) }).await;
                this.update(cx, |this, cx| {
                    if let Some(details) = this.addon_details.as_mut().filter(|details| details.id == id) {
                        match result {
                            Ok(text) => {
                                details.readme = parse(&text);
                                details.readme_note = None;
                            }
                            Err(error) => details.readme_note = Some(error),
                        }
                        cx.notify();
                    }
                })
                .ok();
            }));
        }
        self.addon_details = Some(details);
        cx.notify();
    }

    /// Keys in the search field: it keeps enter and tab, escape leaves it.
    pub(super) fn addon_field_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(search) = &self.addon_search else {
            return false;
        };
        if !search.view.read(cx).focus_handle(cx).is_focused(window) {
            return false;
        }
        match key {
            "escape" => self.focus_active(window, cx),
            "enter" | "tab" => {}
            _ => return false,
        }
        true
    }

    // Drawing

    pub(super) fn render_addons_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let body = if let Some(add_on) = &self.addon_consent {
            self.render_addon_consent(add_on, cx)
        } else if let Some((add_on, data)) = &self.addon_uninstall {
            self.render_addon_uninstall(add_on, *data, cx)
        } else if let Some(details) = &self.addon_details {
            self.render_addon_details(details, cx)
        } else {
            self.render_addon_list(cx)
        };
        div()
            .id("addons-panel")
            .flex()
            .flex_col()
            .flex_none()
            .w(self.file_panel_width)
            .h_full()
            .p(px(8.))
            .overflow_y_scroll()
            .drag_over::<ExternalPaths>(|style, _, _, _| style.bg(theme::color(theme::palette().panel)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if let Some(path) = paths.paths().first() {
                    this.install_addon_path(path.clone(), cx);
                }
            }))
            .child(body)
            .into_any_element()
    }

    fn addon_button(&self, id: impl Into<gpui::ElementId>, label: impl Into<SharedString>, primary: bool, cx: &mut Context<Self>, handler: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> gpui::Stateful<gpui::Div> {
        let palette = theme::palette();
        div()
            .id(id)
            .flex_none()
            .px(px(8.))
            .py(px(3.))
            .rounded(px(4.))
            .cursor_pointer()
            .font_weight(FontWeight::SEMIBOLD)
            .bg(theme::color(if primary { palette.accent } else { palette.divider }))
            .when(primary, |style| style.text_color(theme::color(palette.on_accent)))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                handler(this, cx);
            }))
            .child(label.into())
    }

    /// On or off, like a light switch.
    fn addon_switch(&self, id: impl Into<gpui::ElementId>, on: bool, cx: &mut Context<Self>, handler: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> gpui::Stateful<gpui::Div> {
        let palette = theme::palette();
        div()
            .id(id)
            .flex()
            .flex_none()
            .w(px(28.))
            .h(px(16.))
            .p(px(2.))
            .rounded_full()
            .cursor_pointer()
            .when(on, |style| style.justify_end())
            .bg(theme::color(if on { palette.accent } else { palette.divider }))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                handler(this, cx);
            }))
            .child(div().size(px(12.)).rounded_full().bg(theme::color(if on { palette.on_accent } else { palette.ui_muted })))
    }

    fn catalog_install_button(&self, id: impl Into<gpui::ElementId>, label: impl Into<String>, entry: CatalogEntry, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let busy = self.installing.as_deref() == Some(entry.id.as_str());
        let label: String = if busy { "Installing…".to_string() } else { label.into() };
        self.addon_button(id, label, true, cx, move |this, cx| this.install_from_catalog(entry.clone(), cx))
    }

    #[allow(clippy::too_many_arguments)]
    fn addon_row(&self, id: (&'static str, usize), add_on_id: String, icon: Option<PathBuf>, title: String, line: String, chips: Vec<AnyElement>, right: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let palette = theme::palette();
        // The description runs below the button, so a narrow panel keeps room for it.
        div()
            .id(id)
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(2.))
            .p(px(6.))
            .rounded(px(4.))
            .cursor_pointer()
            .hover(|style| style.bg(theme::color(palette.panel)))
            .on_click(cx.listener(move |this, _, _, cx| this.open_addon_details(add_on_id.clone(), cx)))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .items_center()
                    .child(addon_icon(icon, 20.))
                    .child(div().flex().flex_1().min_w_0().gap(px(6.)).items_center().child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(title)).children(chips))
                    .child(div().flex_none().child(right)),
            )
            .child(div().pl(px(28.)).text_color(theme::color(palette.ui_muted)).line_clamp(2).text_ellipsis().child(line))
            .into_any_element()
    }

    fn render_addon_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = theme::palette();
        let query = self.addon_query(cx);
        let matches = |name: &str, author: &str, description: &str, id: &str| query.is_empty() || [name, author, description, id].iter().any(|text| text.to_lowercase().contains(&query));
        let catalog: &[CatalogEntry] = if let CatalogState::Ready(entries) = &self.catalog { entries } else { &[] };

        let installed: Vec<AnyElement> = self
            .installed_addons
            .iter()
            .filter(|add_on| matches(&add_on.manifest.name, &add_on.manifest.author, &add_on.manifest.description, &add_on.manifest.id))
            .enumerate()
            .map(|(index, add_on)| {
                let manifest = &add_on.manifest;
                let mut chips = Vec::new();
                if self.addon_update(&manifest.id).is_some() {
                    chips.push(chip("Update", palette.accent_soft).into_any_element());
                }
                if addons::needs_newer_editor(manifest).is_some() {
                    chips.push(chip("Needs newer Editor", palette.error_panel).into_any_element());
                }
                let toggled = add_on.clone();
                let enabled = add_on.enabled;
                let switch = self.addon_switch(("addon-switch", index), enabled, cx, move |this, cx| this.request_addon_enabled(&toggled, !enabled, cx)).into_any_element();
                let line = if manifest.description.is_empty() { format!("{} · {}", manifest.version, manifest.author) } else { manifest.description.clone() };
                self.addon_row(("addon-row", index), manifest.id.clone(), add_on.icon(), manifest.name.clone(), line, chips, switch, cx)
            })
            .collect();

        let available: Vec<AnyElement> = catalog
            .iter()
            .filter(|entry| entry.fits_this_editor() && !self.installed_addons.iter().any(|add_on| add_on.manifest.id == entry.id))
            .filter(|entry| matches(&entry.name, &entry.author, &entry.description, &entry.id))
            .enumerate()
            .map(|(index, entry)| {
                let button = self.catalog_install_button(("addon-install", index), "Install", entry.clone(), cx).into_any_element();
                self.addon_row(("addon-available", index), entry.id.clone(), entry.icon_path.clone(), entry.name.clone(), entry.description.clone(), Vec::new(), button, cx)
            })
            .collect();
        let catalog_note = match &self.catalog {
            CatalogState::Idle | CatalogState::Loading => Some("Looking for add-ons…".to_string()),
            CatalogState::Failed(error) => Some(format!("Cannot reach the catalog. {error}")),
            CatalogState::Ready(_) if available.is_empty() && query.is_empty() => Some("Everything in the catalog is installed.".to_string()),
            CatalogState::Ready(_) if available.is_empty() => Some("Nothing in the catalog matches.".to_string()),
            CatalogState::Ready(_) => None,
        };

        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Add-ons"))
                    .child(self.addon_button("addon-refresh", "Refresh", false, cx, |this, cx| this.fetch_catalog(cx))),
            )
            .children(self.addon_search.as_ref().map(|search| {
                let empty = search.view.read(cx).state.buffer().is_empty();
                div()
                    .relative()
                    .flex_none()
                    .h(px(theme::code_line_height() + 8.))
                    .py(px(4.))
                    .px(px(6.))
                    .rounded(px(4.))
                    .overflow_hidden()
                    .bg(theme::color(palette.bg))
                    .border_1()
                    .border_color(theme::color(palette.divider))
                    .child(search.view.clone())
                    .when(empty, |element| {
                        element.child(
                            div()
                                .absolute()
                                .top(px(4.))
                                .left(px(13.))
                                .font_family(theme::code_font())
                                .text_size(px(theme::code_font_size()))
                                .line_height(px(theme::code_line_height()))
                                .text_color(theme::color(palette.ui_muted))
                                .child("Search add-ons"),
                        )
                    })
            }))
            .child(heading("Installed"))
            .when(installed.is_empty(), |element| element.child(muted(if query.is_empty() { "No add-ons are installed." } else { "No installed add-on matches." })))
            .children(installed)
            .child(heading("Available"))
            .children(catalog_note.map(muted))
            .children(available)
            .child(div().h(px(1.)).my(px(6.)).bg(theme::color(palette.divider)))
            .child(div().flex().child(self.addon_button("addon-install-file", "Install from file…", false, cx, |this, cx| this.prompt_install_addon(cx))))
            .child(muted("Add-ons run with your user rights and have no sandbox, so turn on only those you trust. A package or folder can also be dropped here."))
            .child(muted("The catalog is the repository sudo-Oliver/editor-addons, where each entry is reviewed. It is asked only while this view shows."))
            .into_any_element()
    }

    fn render_addon_details(&self, details: &AddonDetails, cx: &mut Context<Self>) -> AnyElement {
        let palette = theme::palette();
        let installed = self.installed_addons.iter().find(|add_on| add_on.manifest.id == details.id).cloned();
        let entry = match &self.catalog {
            CatalogState::Ready(entries) => entries.iter().find(|entry| entry.id == details.id).cloned(),
            _ => None,
        };
        let back = div()
            .id("addon-back")
            .flex()
            .flex_none()
            .gap(px(4.))
            .items_center()
            .cursor_pointer()
            .text_color(theme::color(palette.ui_muted))
            .on_click(cx.listener(|this, _, _, cx| {
                this.addon_details = None;
                cx.notify();
            }))
            .child("< Add-ons");
        let (name, version, author, description, icon, permissions) = match (&installed, &entry) {
            (Some(add_on), _) => {
                let manifest = &add_on.manifest;
                (manifest.name.clone(), manifest.version.clone(), manifest.author.clone(), manifest.description.clone(), add_on.icon(), manifest.permissions.clone())
            }
            (None, Some(entry)) => (entry.name.clone(), entry.version.clone(), entry.author.clone(), entry.description.clone(), entry.icon_path.clone(), entry.permissions.clone()),
            (None, None) => return div().flex().flex_col().gap(px(8.)).child(back).child(muted("This add-on is gone.")).into_any_element(),
        };
        let panel = self.addon_panels.iter().find(|panel_entry| panel_entry.panel.read(cx).add_on.manifest.id == details.id).map(|panel_entry| panel_entry.panel.clone());

        let mut actions: Vec<AnyElement> = Vec::new();
        match &installed {
            Some(add_on) => {
                let toggled = add_on.clone();
                let enabled = add_on.enabled;
                actions.push(self.addon_button("addon-enable", if enabled { "Turn off" } else { "Turn on" }, !enabled, cx, move |this, cx| this.request_addon_enabled(&toggled, !enabled, cx)).into_any_element());
                if let Some(update) = self.addon_update(&details.id) {
                    let label = format!("Update to {}", update.version);
                    actions.push(self.catalog_install_button("addon-update", label, update, cx).into_any_element());
                }
                let removed = add_on.clone();
                actions.push(
                    self.addon_button("addon-uninstall", "Uninstall", false, cx, move |this, cx| {
                        this.addon_uninstall = Some((removed.clone(), true));
                        cx.notify();
                    })
                    .into_any_element(),
                );
            }
            None => {
                if let Some(entry) = entry.clone() {
                    actions.push(self.catalog_install_button("addon-install-one", "Install", entry, cx).into_any_element());
                }
            }
        }

        let mut facts: Vec<String> = Vec::new();
        if let Some(panel) = &panel {
            facts.push(panel.read(cx).state());
        } else if installed.as_ref().is_some_and(|add_on| !add_on.enabled) {
            facts.push("Off".to_string());
        }
        if let Some(size) = details.size {
            facts.push(crate::storage::human(size).replace(' ', "\u{a0}"));
        }
        let needs = installed.as_ref().and_then(|add_on| addons::needs_newer_editor(&add_on.manifest));
        let commands: Vec<AnyElement> = installed
            .iter()
            .flat_map(|add_on| add_on.manifest.commands.clone())
            .map(|command| div().flex().flex_none().justify_between().gap(px(8.)).child(div().min_w_0().child(command.label)).child(muted(command.keys.join(", "))).into_any_element())
            .collect();
        let base = installed.as_ref().map(|add_on| add_on.directory.clone());

        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(back)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(10.))
                    .items_center()
                    .child(addon_icon(icon, 32.))
                    .child(div().flex().flex_col().min_w_0().child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(name)).child(muted(format!("{version} · {author}")))),
            )
            .when(!description.is_empty(), |element| element.child(div().flex_none().child(description)))
            .when(!facts.is_empty(), |element| element.child(muted(facts.join(" · "))))
            .children(needs.map(|reason| div().flex_none().p(px(6.)).rounded(px(4.)).bg(theme::color(palette.error_panel)).child(reason)))
            .child(div().flex().flex_wrap().flex_none().gap(px(6.)).children(actions))
            .child(heading("Permissions"))
            .when(permissions.is_empty(), |element| element.child(muted("Asks the editor for nothing.")))
            .children(permissions.iter().map(|permission| div().flex_none().child(permission.description()).into_any_element()))
            .when(!commands.is_empty(), |element| element.child(heading("Commands")).children(commands))
            .child(div().h(px(1.)).my(px(4.)).bg(theme::color(palette.divider)))
            .children(details.readme_note.clone().map(muted))
            .when(details.readme.is_empty() && details.readme_note.is_none(), |element| element.child(muted("This add-on has no README.")))
            .children(details.readme.iter().enumerate().map(|(index, block)| markdown_view::block(index, block, Look::PANEL, base.as_deref(), |_, _| None)))
            .into_any_element()
    }

    fn render_addon_consent(&self, add_on: &Installed, cx: &mut Context<Self>) -> AnyElement {
        let palette = theme::palette();
        let manifest = &add_on.manifest;
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().flex().gap(px(10.)).items_center().child(addon_icon(add_on.icon(), 28.)).child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(format!("Turn on {}?", manifest.name))))
            .child(muted(format!("{} · by {}", manifest.version, manifest.author)))
            .child(
                div()
                    .flex_none()
                    .p(px(8.))
                    .rounded(px(4.))
                    .bg(theme::color(palette.error_panel))
                    .child("An add-on is a program that runs with your user rights, without a sandbox. It can read and change your files like any program you start. Turn it on only if you trust its author."),
            )
            .child(heading("It may ask the editor to"))
            .when(manifest.permissions.is_empty(), |element| element.child(muted("Nothing beyond showing its panel.")))
            .children(manifest.permissions.iter().map(|permission| div().flex_none().child(permission.description()).into_any_element()))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .pt(px(4.))
                    .child(self.addon_button("addon-consent-yes", "Turn on", true, cx, |this, cx| this.confirm_addon_consent(cx)))
                    .child(self.addon_button("addon-consent-no", "Cancel", false, cx, |this, cx| {
                        this.addon_consent = None;
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    fn render_addon_uninstall(&self, add_on: &Installed, data: bool, cx: &mut Context<Self>) -> AnyElement {
        let palette = theme::palette();
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(format!("Uninstall {}?", add_on.manifest.name)))
            .child(
                div()
                    .id("addon-uninstall-data")
                    .flex()
                    .flex_none()
                    .gap(px(8.))
                    .items_start()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some((_, data)) = this.addon_uninstall.as_mut() {
                            *data = !*data;
                        }
                        cx.notify();
                    }))
                    .child(
                        // A tick in the text color, as add-on dialogs draw it.
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .mt(px(3.))
                            .size(px(14.))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(theme::color(palette.ui_muted))
                            .when(data, |style| style.child(gpui::svg().path("icons/check.svg").size(px(12.)).text_color(theme::color(palette.ui_text)))),
                    )
                    .child(div().flex_1().min_w_0().child("Also delete its data and the passwords it saved")),
            )
            .child(muted("Your projects and their files stay as they are."))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .pt(px(4.))
                    .child(self.addon_button("addon-uninstall-yes", "Uninstall", true, cx, |this, cx| this.confirm_addon_uninstall(cx)))
                    .child(self.addon_button("addon-uninstall-no", "Cancel", false, cx, |this, cx| {
                        this.addon_uninstall = None;
                        cx.notify();
                    })),
            )
            .into_any_element()
    }
}
