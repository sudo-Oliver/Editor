//! The panel for staging, committing, branches and history. Git runs only
//! while the panel is visible, because status can start programs named in the
//! config of a repository.

use std::{
    ops::Range,
    path::{Path, PathBuf},
};

use build::{child_path, find_tool};
use git::{Commit, FileChange, GitError, GraphRow, Lanes, PAGE_SIZE, Program, PullOutcome, Repository, Status};
use gpui::{
    AnyElement, Bounds, Context, Entity, EventEmitter, Focusable, FontWeight, PathBuilder, Pixels, Render,
    SharedString, Task, UniformListScrollHandle, WeakEntity, Window, canvas, div, fill, point, prelude::*, px, size, svg,
    uniform_list,
};

use crate::{actions::Recompile, editor_view::EditorView, theme, workspace::Workspace};

const COMMIT_ROW_HEIGHT: f32 = 38.0;
const LANE_WIDTH: f32 = 10.0;
const MAX_LANES_SHOWN: usize = 8;
/// A folder of generated files should not cost thousands of rows.
const MAX_FILES_SHOWN: usize = 500;
const MAX_REFS_SHOWN: usize = 2;
/// How close to the end of the list the next page starts to load.
const LOAD_MARGIN: usize = 40;
fn lane_colors() -> [u32; 6] {
    let palette = theme::palette();
    [palette.function, palette.keyword, palette.string, palette.st_green, palette.focus, palette.st_insert]
}

type Handler = Box<dyn Fn(&mut GitPanel, &mut Context<GitPanel>)>;
/// The icon and the action of a button in a list row.
type RowAction = Option<(&'static str, Handler)>;

pub enum GitPanelEvent {
    OpenFile(PathBuf),
    PickBranch,
    /// Git changed files or the branch.
    Changed(Option<String>),
    /// The panel read the status, which the tree shows as well.
    Status(Repository, Status),
    /// A remote at this host wants a login. The action runs again after it.
    SignIn { host: String },
    /// A merge stopped at conflicts in these files, by absolute path.
    Conflicts(Vec<PathBuf>),
    /// Show what a commit changed.
    ShowCommit { title: String, patch: String },
}

/// What talked to a remote last, to try again after a login.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkAction {
    Pull,
    Push,
    CommitAndPush,
    /// Creates a repository on GitHub and pushes to it.
    Publish,
}

enum RepoState {
    /// Nothing has been read yet.
    Unknown,
    NoProject,
    GitMissing,
    NoRepository,
    Ready(Repository),
}

pub struct GitPanel {
    workspace: WeakEntity<Workspace>,
    root: Option<PathBuf>,
    program: Option<Program>,
    state: RepoState,
    status: Status,
    /// Why the last action failed. Stays until the next action.
    error: Option<String>,
    /// Why reading failed. Goes with the next read that works.
    read_error: Option<String>,
    busy: bool,
    visible: bool,
    commit_box: Entity<EditorView>,
    show_history: bool,
    commits: Vec<Commit>,
    rows: Vec<GraphRow>,
    lanes: Lanes,
    /// How many lanes the loaded rows use.
    lanes_used: usize,
    /// Equals the refs of the loaded history. A difference reloads it.
    history_refs: Option<String>,
    history_done: bool,
    history_task: Option<Task<()>>,
    history_scroll: UniformListScrollHandle,
    refresh_task: Option<Task<()>>,
    refresh_again: bool,
    action_task: Option<Task<()>>,
    /// A merge waits for its conflicts to be solved.
    merging: bool,
    /// A commit message made from the changes, for an empty field.
    suggestion: Option<String>,
    last_network: Option<NetworkAction>,
    /// The repository has a remote to push to.
    has_remote: bool,
    /// Apple's developer tools, which bring git, are being installed.
    installing_git: bool,
    git_looked: Option<std::time::Instant>,
}

impl EventEmitter<GitPanelEvent> for GitPanel {}

impl GitPanel {
    pub fn new(workspace: WeakEntity<Workspace>, cx: &mut Context<Self>) -> Self {
        let commit_box = cx.new(|cx| {
            let mut view = EditorView::new("", None, cx);
            view.set_plain();
            view
        });
        cx.observe(&commit_box, |_, _, cx| cx.notify()).detach();
        Self {
            workspace,
            root: None,
            program: None,
            state: RepoState::Unknown,
            status: Status::default(),
            error: None,
            read_error: None,
            busy: false,
            visible: false,
            commit_box,
            show_history: true,
            commits: Vec::new(),
            rows: Vec::new(),
            lanes: Lanes::default(),
            lanes_used: 1,
            history_refs: None,
            history_done: false,
            history_task: None,
            history_scroll: UniformListScrollHandle::new(),
            refresh_task: None,
            refresh_again: false,
            action_task: None,
            merging: false,
            suggestion: None,
            last_network: None,
            has_remote: true,
            installing_git: false,
            git_looked: None,
        }
    }

    pub fn set_suggestion(&mut self, suggestion: Option<String>, cx: &mut Context<Self>) {
        if self.suggestion != suggestion {
            self.suggestion = suggestion;
            cx.notify();
        }
    }

    /// Puts the suggestion into the empty field, to edit it. Returns whether
    /// there was one to take.
    pub fn take_suggestion(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(suggestion) = self.suggestion.clone() else {
            return false;
        };
        if !self.commit_box.read(cx).state.buffer().is_empty() {
            return false;
        }
        self.commit_box.update(cx, |view, cx| {
            view.state.reload(&suggestion);
            view.state.set_selections(vec![editor_core::Selection::cursor(suggestion.len())]);
            cx.notify();
        });
        true
    }

    /// Focuses the commit message, for the shortcut that opens the panel.
    pub fn focus_commit_box(&self, window: &mut Window, cx: &mut gpui::App) {
        window.focus(&self.commit_box.read(cx).focus_handle(cx), cx);
    }

    /// Runs the network action that last asked for a login, after one.
    pub fn retry_network(&mut self, cx: &mut Context<Self>) {
        match self.last_network {
            Some(NetworkAction::Pull) => self.pull(cx),
            Some(NetworkAction::Push) => self.push(cx),
            Some(NetworkAction::CommitAndPush) => self.push(cx),
            Some(NetworkAction::Publish) => self.publish(cx),
            None => {}
        }
    }

    pub fn set_root(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) {
        self.root = root;
        self.state = RepoState::Unknown;
        self.status = Status::default();
        self.error = None;
        self.read_error = None;
        self.reset_history();
        self.refresh(cx);
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible != visible {
            self.visible = visible;
            self.refresh(cx);
        }
    }

    pub fn repository(&self) -> Option<Repository> {
        match &self.state {
            RepoState::Ready(repository) => Some(repository.clone()),
            _ => None,
        }
    }

    pub fn contains_focus(&self, window: &Window, cx: &gpui::App) -> bool {
        self.commit_box.read(cx).focus_handle(cx).is_focused(window)
    }

    pub fn show_history_section(&mut self, cx: &mut Context<Self>) {
        self.show_history = true;
        self.load_history(cx);
        cx.notify();
    }

    fn reset_history(&mut self) {
        self.commits.clear();
        self.rows.clear();
        self.lanes = Lanes::default();
        self.lanes_used = 1;
        self.history_refs = None;
        self.history_done = false;
        self.history_task = None;
    }

    /// Reads the repository again. Calls during a read lead to one more read.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        if self.refresh_task.is_some() {
            self.refresh_again = true;
            return;
        }
        let Some(root) = self.root.clone() else {
            self.state = RepoState::NoProject;
            cx.notify();
            return;
        };
        // Looking for git may start xcode-select, so a missing git is looked
        // for again only now and then, not on every change of a file.
        if self.program.is_none() && self.git_looked.is_none_or(|looked| looked.elapsed() > std::time::Duration::from_secs(30)) {
            self.git_looked = Some(std::time::Instant::now());
            self.program = program();
        }
        let Some(program) = self.program.clone() else {
            self.state = RepoState::GitMissing;
            cx.notify();
            return;
        };
        self.refresh_task = Some(cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { read_repository(&program, &root) }).await;
            this.update(cx, |this, cx| {
                this.refresh_task = None;
                this.apply_read(result, cx);
                if std::mem::take(&mut this.refresh_again) {
                    this.refresh(cx);
                }
            })
            .ok();
        }));
    }

    fn apply_read(&mut self, result: Result<Option<RepositoryRead>, String>, cx: &mut Context<Self>) {
        self.read_error = result.as_ref().err().cloned();
        match result {
            Err(_) => {}
            Ok(None) => {
                self.state = RepoState::NoRepository;
                self.status = Status::default();
                self.reset_history();
            }
            Ok(Some(read)) => {
                cx.emit(GitPanelEvent::Status(read.repository.clone(), read.status.clone()));
                let branch_changed = self.status.branch != read.status.branch;
                self.merging = read.merging;
                self.has_remote = read.has_remote;
                self.state = RepoState::Ready(read.repository);
                self.status = read.status;
                if self.history_refs.as_deref() != Some(&read.refs) {
                    self.reset_history();
                    self.history_refs = Some(read.refs);
                    self.load_history(cx);
                }
                if branch_changed {
                    cx.emit(GitPanelEvent::Changed(self.status.branch.clone()));
                }
            }
        }
        cx.notify();
    }

    /// Loads the next page, unless one is on its way or none is left.
    fn load_history(&mut self, cx: &mut Context<Self>) {
        if self.history_done || self.history_task.is_some() || !self.show_history {
            return;
        }
        let Some(repository) = self.repository() else {
            return;
        };
        // A branch without commits has no history for `git log` to read.
        if self.status.oid.is_none() {
            self.history_done = true;
            return;
        }
        let skip = self.commits.len();
        self.history_task = Some(cx.spawn(async move |this, cx| {
            let page = cx.background_spawn(async move { repository.log(skip) }).await;
            this.update(cx, |this, cx| {
                this.history_task = None;
                match page {
                    Ok(page) => {
                        this.history_done = page.len() < PAGE_SIZE;
                        for commit in &page {
                            let row = this.lanes.next_row(&commit.hash, &commit.parents);
                            let widest = row.through.iter().chain(&row.incoming).chain(&row.outgoing).chain([&row.column]).max();
                            this.lanes_used = this.lanes_used.max(widest.map_or(1, |lane| lane + 1));
                            this.rows.push(row);
                        }
                        this.commits.extend(page);
                    }
                    Err(error) => {
                        this.history_done = true;
                        this.error = Some(error);
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Open documents go to disk first, because git reads files from there.
    fn save_documents(&self, cx: &mut Context<Self>) -> bool {
        self.workspace.update(cx, |workspace, cx| workspace.save_all(cx)).unwrap_or(false)
    }

    /// Runs one change at a time, in the background.
    pub fn run(&mut self, cx: &mut Context<Self>, action: impl FnOnce(&Repository) -> Result<(), String> + Send + 'static) {
        self.run_networked(cx, move |repository| action(repository).map_err(GitError::from));
    }

    /// Like `run`, for actions whose failure may be a missing login.
    fn run_networked(&mut self, cx: &mut Context<Self>, action: impl FnOnce(&Repository) -> Result<(), GitError> + Send + 'static) {
        if self.busy {
            return;
        }
        let Some(repository) = self.repository() else {
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        self.action_task = Some(cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { action(&repository) }).await;
            this.update(cx, |this, cx| {
                this.finish_action(result, cx);
            })
            .ok();
        }));
    }

    fn finish_action(&mut self, result: Result<(), GitError>, cx: &mut Context<Self>) {
        self.busy = false;
        self.action_task = None;
        if let Err(GitError::Auth { host }) = &result {
            cx.emit(GitPanelEvent::SignIn { host: host.clone() });
        }
        self.error = result.err().map(|error| error.to_string());
        self.refresh(cx);
        cx.emit(GitPanelEvent::Changed(self.status.branch.clone()));
        cx.notify();
    }

    fn change_with_saved_files(
        &mut self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&Repository) -> Result<(), String> + Send + 'static,
    ) {
        if self.save_documents(cx) {
            self.run(cx, action);
        }
    }

    fn init(&mut self, cx: &mut Context<Self>) {
        let (Some(program), Some(root)) = (self.program.clone(), self.root.clone()) else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        self.action_task = Some(cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { program.init(&root).map(drop).map_err(GitError::from) }).await;
            this.update(cx, |this, cx| this.finish_action(result, cx)).ok();
        }));
        cx.notify();
    }

    fn commit_message(&self, cx: &gpui::App) -> String {
        self.commit_box.read(cx).state.buffer().to_string().trim().to_string()
    }

    /// The typed message, or else the suggestion.
    fn message_or_suggestion(&self, cx: &gpui::App) -> String {
        let typed = self.commit_message(cx);
        if typed.is_empty() { self.suggestion.clone().unwrap_or_default() } else { typed }
    }

    fn can_commit(&self, cx: &gpui::App) -> bool {
        !self.busy && !self.merging && !self.status.files.is_empty() && !self.message_or_suggestion(cx).is_empty()
    }

    /// Commits what is staged, or every change when nothing is, and pushes
    /// after that if asked to.
    pub fn commit_and_maybe_push(&mut self, push: bool, cx: &mut Context<Self>) {
        if !self.can_commit(cx) || !self.save_documents(cx) {
            return;
        }
        let Some(repository) = self.repository() else {
            return;
        };
        let message = self.message_or_suggestion(cx);
        let stage_everything = !self.status.files.iter().any(|file| file.staged.is_some());
        if push {
            self.last_network = Some(NetworkAction::CommitAndPush);
        }
        self.busy = true;
        self.error = None;
        self.action_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    if stage_everything {
                        repository.stage_all()?;
                    }
                    repository.commit(&message)?;
                    if push {
                        // The commit stays, also when the push fails.
                        repository.push().map_err(|error| match error {
                            GitError::Auth { host } => GitError::Auth { host },
                            GitError::Other(message) => GitError::Other(format!("Committed. The push failed: {message}")),
                        })?;
                    }
                    Ok::<(), GitError>(())
                })
                .await;
            this.update(cx, |this, cx| {
                // A failed commit keeps the message for the next try.
                if result.is_ok() {
                    this.commit_box.update(cx, |view, cx| view.clear(cx));
                }
                this.finish_action(result, cx);
            })
            .ok();
        }));
        cx.notify();
    }

    /// An agent's checkpoint: saves, stages every change and commits it. Never pushes.
    #[cfg(feature = "agent")]
    /// Commits every change. The caller saves first: this runs inside an
    /// update of the workspace, which saving would update again.
    pub fn checkpoint(&mut self, message: String, cx: &mut Context<Self>) -> Result<(), String> {
        if self.busy {
            return Err("git is busy; try again in a moment.".to_string());
        }
        // The panel reads the repository only while it shows: an agent's
        // checkpoint must work with it closed too.
        let repository = match self.repository() {
            Some(repository) => repository,
            None => {
                let root = self.root.clone().ok_or("No project is open.")?;
                if self.program.is_none() {
                    self.program = program();
                }
                let program = self.program.clone().ok_or("git is not installed. The Git panel sets it up.")?;
                program.discover(&root)?.ok_or("The project is not a git repository. The Git panel makes it one.")?
            }
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        self.action_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    repository.stage_all()?;
                    repository.commit(&message)
                })
                .await;
            this.update(cx, |this, cx| this.finish_action(result.map_err(GitError::from), cx)).ok();
        }));
        Ok(())
    }

    fn commit(&mut self, cx: &mut Context<Self>) {
        self.commit_and_maybe_push(false, cx);
    }

    fn push(&mut self, cx: &mut Context<Self>) {
        self.last_network = Some(NetworkAction::Push);
        self.run_networked(cx, Repository::push);
    }

    /// Puts the project into a new private repository on GitHub, after a
    /// sign-in when there is none yet.
    fn publish(&mut self, cx: &mut Context<Self>) {
        self.last_network = Some(NetworkAction::Publish);
        let folder = self.root.as_deref().and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let has_commit = self.status.oid.is_some();
        self.run_networked(cx, move |repository| {
            let Some(token) = crate::git_login::token(crate::github::HOST) else {
                return Err(GitError::Auth { host: crate::github::HOST.to_string() });
            };
            let url = crate::github::create_repository(&token, &crate::github::repository_name(&folder), true)?;
            repository.add_origin(&url)?;
            // A repository without a commit has nothing to push yet; the first
            // commit and push send it.
            if has_commit { repository.push() } else { Ok(()) }
        });
    }

    /// Opens Apple's dialog for its developer tools, which bring git, and
    /// reads the repository once they are there. On Windows it installs Git
    /// for Windows itself.
    fn install_git(&mut self, cx: &mut Context<Self>) {
        if self.installing_git {
            return;
        }
        self.installing_git = true;
        self.error = None;
        cx.notify();
        self.action_task = Some(cx.spawn(async move |this, cx| {
            #[cfg(windows)]
            let result = cx.background_spawn(async move { crate::toolchain::install_git(&Default::default(), &std::sync::atomic::AtomicBool::new(false)) }).await;
            #[cfg(not(windows))]
            let result = cx.background_spawn(async move { crate::toolchain::install_developer_tools(&std::sync::atomic::AtomicBool::new(false)) }).await;
            this.update(cx, |this, cx| {
                this.installing_git = false;
                this.action_task = None;
                this.error = result.err();
                this.program = None;
                this.git_looked = None;
                this.refresh(cx);
            })
            .ok();
        }));
    }

    /// Merges what others pushed. Conflicts stop the merge for the user to
    /// solve in the editor.
    fn pull(&mut self, cx: &mut Context<Self>) {
        if self.busy || !self.save_documents(cx) {
            return;
        }
        let Some(repository) = self.repository() else {
            return;
        };
        self.last_network = Some(NetworkAction::Pull);
        self.busy = true;
        self.error = None;
        cx.notify();
        let root = repository.root().to_path_buf();
        self.action_task = Some(cx.spawn(async move |this, cx| {
            let outcome = cx.background_spawn(async move { repository.pull_merge() }).await;
            this.update(cx, |this, cx| match outcome {
                Ok(PullOutcome::Conflicts(files)) => {
                    this.merging = true;
                    cx.emit(GitPanelEvent::Conflicts(files.iter().map(|file| root.join(file)).collect()));
                    this.finish_action(Err(GitError::Other(format!("The merge stopped at conflicts in {} files. Solve them in the editor, then finish the merge.", files.len()))), cx);
                }
                Ok(_) => this.finish_action(Ok(()), cx),
                Err(error) => this.finish_action(Err(error), cx),
            })
            .ok();
        }));
    }

    /// Records the merge once no conflict markers are left.
    fn finish_merge(&mut self, cx: &mut Context<Self>) {
        if !self.save_documents(cx) {
            return;
        }
        let files: Vec<String> = self.status.files.iter().filter(|file| file.conflicted).map(|file| file.path.clone()).collect();
        self.run(cx, move |repository| {
            let left: Vec<&String> = files
                .iter()
                .filter(|file| std::fs::read_to_string(repository.root().join(file)).is_ok_and(|text| !editor_core::conflicts::conflicts(&text).is_empty()))
                .collect();
            if !left.is_empty() {
                let names: Vec<&str> = left.iter().map(|file| file.as_str()).collect();
                return Err(format!("Conflicts are left in {}.", names.join(", ")));
            }
            repository.finish_merge(&files)
        });
    }

    fn abort_merge(&mut self, cx: &mut Context<Self>) {
        self.run(cx, Repository::abort_merge);
    }

    fn show_commit(&mut self, index: usize, cx: &mut Context<Self>) {
        let (Some(repository), Some(commit)) = (self.repository(), self.commits.get(index)) else {
            return;
        };
        let (oid, title) = (commit.hash.clone(), commit.subject.clone());
        cx.spawn(async move |this, cx| {
            let patch = cx.background_spawn(async move { repository.commit_patch(&oid) }).await;
            this.update(cx, |this, cx| match patch {
                Ok(patch) => cx.emit(GitPanelEvent::ShowCommit { title, patch }),
                Err(error) => {
                    this.error = Some(error);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn icon(name: &'static str, size: f32, color: u32) -> impl IntoElement {
        svg().path(format!("icons/{name}.svg")).size(px(size)).flex_none().text_color(theme::color(color))
    }

    fn icon_button(
        &self,
        id: impl Into<gpui::ElementId>,
        icon: &'static str,
        cx: &mut Context<Self>,
        handler: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        let busy = self.busy;
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(22.))
            .rounded(px(4.))
            .when(!busy, |style| style.cursor_pointer().hover(|style| style.bg(theme::color(theme::palette().divider))))
            .when(busy, |style| style.opacity(0.5))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if !this.busy {
                    handler(this, cx);
                }
            }))
            .child(Self::icon(icon, 14., theme::palette().ui_text))
    }

    fn render_head(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let branch: SharedString = match (&self.status.branch, &self.status.oid) {
            (Some(branch), _) => branch.clone().into(),
            (None, Some(oid)) => oid.chars().take(7).collect::<String>().into(),
            (None, None) => "No branch".into(),
        };
        let counts = (self.status.ahead > 0 || self.status.behind > 0)
            .then(|| format!("↑{} ↓{}", self.status.ahead, self.status.behind));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .h(px(32.))
            .px(px(6.))
            .child(
                div()
                    .id("git-branch")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(5.))
                    .h(px(24.))
                    .px(px(4.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .font_weight(FontWeight::SEMIBOLD)
                    .hover(|style| style.bg(theme::color(theme::palette().divider)))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(GitPanelEvent::PickBranch)))
                    .child(Self::icon("git-branch", 14., theme::palette().ui_text))
                    .child(div().min_w_0().truncate().child(branch)),
            )
            .children(counts.map(|counts| div().flex_none().px(px(3.)).text_color(theme::color(theme::palette().ui_muted)).child(counts)))
            .child(self.icon_button("git-pull", "download", cx, |this, cx| this.pull(cx)))
            .child(self.icon_button("git-push", "upload", cx, |this, cx| this.push(cx)))
            .child(self.icon_button("git-refresh", "refresh", cx, |this, cx| this.refresh(cx)))
    }

    fn render_group_title(
        &self,
        id: &'static str,
        title: &'static str,
        count: usize,
        action: RowAction,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(26.))
            .pl(px(10.))
            .pr(px(6.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme::color(theme::palette().ui_muted))
            .child(format!("{title} ({count})"))
            .children(action.map(|(icon, handler)| {
                self.icon_button(id, icon, cx, move |this, cx| handler(this, cx))
            }))
    }

    fn render_file(
        &self,
        id: &'static str,
        index: usize,
        file: &FileChange,
        letter: char,
        action: RowAction,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (directory, name) = split_path(&file.path);
        let path = self.repository().map(|repository| repository.root().join(&file.path));
        let deleted = letter == 'D';
        let color = match letter {
            'A' | '?' => theme::palette().st_green,
            'D' | 'U' => theme::palette().st_red,
            'R' | 'C' => theme::palette().function,
            _ => theme::palette().string,
        };
        div()
            .id((id, index))
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(24.))
            .pl(px(10.))
            .pr(px(6.))
            .when(!deleted, |style| style.cursor_pointer())
            .hover(|style| style.bg(theme::color(theme::palette().panel)))
            .on_click(cx.listener(move |_, _, _, cx| {
                if let Some(path) = path.clone().filter(|_| !deleted) {
                    cx.emit(GitPanelEvent::OpenFile(path));
                }
            }))
            .child(div().flex_none().w(px(10.)).font_family(theme::code_font()).text_color(theme::color(color)).child(letter.to_string()))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(5.))
                    .child(div().flex_none().max_w(gpui::relative(0.75)).truncate().child(name))
                    .child(div().min_w_0().truncate().text_color(theme::color(theme::palette().ui_muted)).child(directory)),
            )
            .children(action.map(|(icon, handler)| {
                self.icon_button(("git-file-action", index_of(id, index)), icon, cx, move |this, cx| handler(this, cx))
            }))
    }

    fn render_changes(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let conflicts: Vec<&FileChange> = self.status.files.iter().filter(|file| file.conflicted).collect();
        let staged: Vec<&FileChange> = self.status.files.iter().filter(|file| file.staged.is_some()).collect();
        let changed: Vec<&FileChange> = self.status.files.iter().filter(|file| file.unstaged.is_some()).collect();
        let nothing = conflicts.is_empty() && staged.is_empty() && changed.is_empty();

        let mut list = div()
            .id("git-changes")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        if nothing {
            list = list.child(div().p(px(10.)).text_color(theme::color(theme::palette().ui_muted)).child("No changes."));
        }
        if self.merging {
            let busy = self.busy;
            let button = |id: &'static str, label: &'static str, primary: bool, cx: &mut Context<Self>, action: fn(&mut Self, &mut Context<Self>)| {
                div()
                    .id(id)
                    .flex_none()
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(4.))
                    .when(!busy, |style| style.cursor_pointer())
                    .bg(theme::color(if primary { theme::palette().accent } else { theme::palette().divider }))
                    .when(primary, |style| style.text_color(theme::color(theme::palette().on_accent)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.busy {
                            action(this, cx);
                        }
                    }))
                    .child(label)
            };
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(10.))
                    .child(div().text_color(theme::color(theme::palette().ui_muted)).child(if conflicts.is_empty() {
                        "All conflicts are solved. Finish the merge to record it."
                    } else {
                        "A merge waits. Open each conflicted file and choose a side for every conflict."
                    }))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(button("git-finish-merge", "Finish merge", true, cx, Self::finish_merge))
                            .child(button("git-abort-merge", "Abort merge", false, cx, Self::abort_merge)),
                    ),
            );
        }
        if !conflicts.is_empty() {
            list = list.child(self.render_group_title("git-conflicts", "Conflicts", conflicts.len(), None, cx));
            for (index, file) in conflicts.iter().take(MAX_FILES_SHOWN).enumerate() {
                list = list.child(self.render_file("git-conflict", index, file, 'U', None, cx));
            }
        }
        if !staged.is_empty() {
            let unstage_all: Handler = Box::new(|this, cx| this.run(cx, Repository::unstage_all));
            list = list.child(self.render_group_title("git-unstage-all", "Staged", staged.len(), Some(("minus", unstage_all)), cx));
            for (index, file) in staged.iter().take(MAX_FILES_SHOWN).enumerate() {
                let owned = (*file).clone();
                let unstage: Handler = Box::new(move |this, cx| {
                    let file = owned.clone();
                    this.run(cx, move |repository| repository.unstage(&file));
                });
                let letter = file.staged.unwrap_or('M');
                list = list.child(self.render_file("git-staged", index, file, letter, Some(("minus", unstage)), cx));
            }
        }
        if !changed.is_empty() {
            let stage_all: Handler = Box::new(|this, cx| this.change_with_saved_files(cx, Repository::stage_all));
            list = list.child(self.render_group_title("git-stage-all", "Changes", changed.len(), Some(("plus", stage_all)), cx));
            for (index, file) in changed.iter().take(MAX_FILES_SHOWN).enumerate() {
                let owned = (*file).clone();
                let stage: Handler = Box::new(move |this, cx| {
                    let file = owned.clone();
                    this.change_with_saved_files(cx, move |repository| repository.stage(&file));
                });
                let letter = file.unstaged.unwrap_or('M');
                list = list.child(self.render_file("git-changed", index, file, letter, Some(("plus", stage)), cx));
            }
        }
        let hidden = conflicts.len().max(staged.len()).max(changed.len()).saturating_sub(MAX_FILES_SHOWN);
        if hidden > 0 {
            list = list.child(div().p(px(10.)).text_color(theme::color(theme::palette().ui_muted)).child(format!("{hidden} more not shown.")));
        }
        list
    }

    fn render_commit_box(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.commit_box.read(cx).state.buffer().is_empty();
        let enabled = self.can_commit(cx);
        let placeholder: SharedString = match &self.suggestion {
            Some(suggestion) => format!("{suggestion} (Tab to edit)").into(),
            None => "Commit message".into(),
        };
        let button = |id: &'static str, label: &'static str, primary: bool, push: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .h(px(26.))
                .rounded(px(4.))
                .font_weight(FontWeight::SEMIBOLD)
                .bg(theme::color(if enabled && primary { theme::palette().accent } else { theme::palette().divider }))
                .when(enabled && primary, |style| style.text_color(theme::color(theme::palette().on_accent)))
                .when(enabled, |style| style.cursor_pointer())
                .when(!enabled, |style| style.text_color(theme::color(theme::palette().ui_muted)))
                .on_click(cx.listener(move |this, _, _, cx| this.commit_and_maybe_push(push, cx)))
                .child(label)
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(6.))
            .p(px(8.))
            .border_t_1()
            .border_color(theme::color(theme::palette().panel))
            .child(
                div()
                    .relative()
                    .h(px(62.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(theme::color(theme::palette().divider))
                    .overflow_hidden()
                    .child(self.commit_box.clone())
                    .when(empty, |element| {
                        element.child(
                            div()
                                .absolute()
                                .top_0()
                                .left(px(6.))
                                .right(px(6.))
                                .font_family(theme::code_font())
                                .text_size(px(theme::code_font_size()))
                                .line_height(px(theme::code_line_height()))
                                .text_color(theme::color(theme::palette().ui_muted))
                                .child(placeholder),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(button("git-commit", "Commit", false, false, cx))
                    .child(button("git-commit-push", if cfg!(windows) { "Commit & Push  Ctrl+Enter" } else { "Commit & Push  ⌘↩" }, true, true, cx)),
            )
    }

    fn render_commit(&self, index: usize, graph_width: f32, cx: &mut Context<Self>) -> AnyElement {
        let commit = &self.commits[index];
        let row = self.rows[index].clone();
        let pills = commit.refs.iter().take(MAX_REFS_SHOWN).map(|name| {
            let name = name.strip_prefix("HEAD -> ").unwrap_or(name).to_string();
            div()
                .flex_none()
                .max_w(px(90.))
                .truncate()
                .px(px(4.))
                .rounded(px(3.))
                .bg(theme::color(theme::palette().accent_soft))
                .text_size(px(11.))
                .child(name)
        });
        div()
            .id(("git-commit-row", index))
            .flex()
            .w_full()
            .h(px(COMMIT_ROW_HEIGHT))
            .pr(px(8.))
            .cursor_pointer()
            .hover(|style| style.bg(theme::color(theme::palette().panel)))
            .on_click(cx.listener(move |this, _, _, cx| this.show_commit(index, cx)))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| paint_graph_row(&row, bounds, window),
                )
                .flex_none()
                .w(px(graph_width))
                .h_full(),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .justify_center()
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .items_center()
                            .gap(px(4.))
                            .children(pills)
                            .child(div().flex_1().min_w_0().truncate().child(commit.subject.clone())),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(theme::color(theme::palette().ui_muted))
                            .child(format!("{} · {}", commit.author, commit.age)),
                    ),
            )
            .into_any_element()
    }

    fn render_history(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.show_history;
        let graph_width = LANE_WIDTH * self.lanes_used.min(MAX_LANES_SHOWN) as f32 + 8.;
        div()
            .flex()
            .flex_col()
            .when(open, |style| style.flex_1().min_h_0())
            .when(!open, |style| style.flex_none())
            .border_t_1()
            .border_color(theme::color(theme::palette().panel))
            .child(
                div()
                    .id("git-history-header")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .h(px(30.))
                    .px(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_history = !this.show_history;
                        this.load_history(cx);
                        cx.notify();
                    }))
                    .child(Self::icon(if open { "chevron-down" } else { "chevron-right" }, 12., theme::palette().ui_text))
                    .child("History"),
            )
            .when(open, |element| {
                element.child(
                    uniform_list(
                        "git-history",
                        self.commits.len(),
                        cx.processor(move |this, range: Range<usize>, _, cx| {
                            if range.end + LOAD_MARGIN >= this.commits.len() {
                                this.load_history(cx);
                            }
                            range.map(|index| this.render_commit(index, graph_width, cx)).collect::<Vec<_>>()
                        }),
                    )
                    .flex_1()
                    .min_h_0()
                    .track_scroll(&self.history_scroll),
                )
            })
    }

    fn primary_button(&self, id: &'static str, cx: &mut Context<Self>, handler: fn(&mut Self, &mut Context<Self>)) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex_none()
            .px(px(10.))
            .py(px(5.))
            .rounded(px(4.))
            .text_center()
            .cursor_pointer()
            .bg(theme::color(theme::palette().accent))
            .text_color(theme::color(theme::palette().on_accent))
            .font_weight(FontWeight::SEMIBOLD)
            .on_click(cx.listener(move |this, _, _, cx| handler(this, cx)))
    }

    fn render_message(&self, message: &'static str, action: Option<(&'static str, gpui::Stateful<gpui::Div>)>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(10.))
            .child(div().text_color(theme::color(theme::palette().ui_muted)).child(message))
            .children(action.map(|(label, button)| button.child(label)))
    }
}

struct RepositoryRead {
    repository: Repository,
    status: Status,
    refs: String,
    merging: bool,
    has_remote: bool,
}

fn read_repository(program: &Program, root: &Path) -> Result<Option<RepositoryRead>, String> {
    let Some(repository) = program.discover(root)? else {
        return Ok(None);
    };
    let status = repository.status()?;
    let refs = repository.refs_fingerprint()?;
    let merging = repository.merge_in_progress();
    let has_remote = repository.has_remote();
    Ok(Some(RepositoryRead { repository, status, refs, merging, has_remote }))
}

/// How to start git, with the editor itself answering for logins.
pub fn program() -> Option<Program> {
    // On a fresh Mac, /usr/bin/git only asks macOS to install Apple's
    // developer tools, in a dialog at a moment nobody expects. The panel
    // offers that install itself instead.
    let path = find_tool("git").filter(|path| path != Path::new("/usr/bin/git") || crate::toolchain::developer_tools())?;
    Some(path).map(|path| Program {
        path,
        path_env: child_path(),
        askpass: std::env::current_exe().ok(),
    })
}

/// Whether a change on disk can matter to the tree, open files or git. Of the
/// internals of `.git`, only what git status and history depend on counts,
/// which leaves out lock files and objects.
pub fn is_watched_path(path: &Path) -> bool {
    // The temp files of a save of ours come and go within it.
    if path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(crate::atomic::TEMP_PREFIX)) {
        return false;
    }
    let mut parts = path.components().map(|part| part.as_os_str());
    while let Some(part) = parts.next() {
        if part == ".build" {
            return false;
        }
        if part == ".git" {
            return parts.next().is_some_and(|inner| {
                inner == "HEAD" || inner == "index" || inner == "FETCH_HEAD" || inner == "packed-refs" || inner == "refs"
            }) && path.extension().is_none_or(|extension| extension != "lock");
        }
    }
    true
}

fn split_path(path: &str) -> (String, String) {
    match path.rsplit_once('/') {
        Some((directory, name)) => (directory.to_string(), name.to_string()),
        None => (String::new(), path.to_string()),
    }
}

/// Keeps the action buttons of the file groups apart.
fn index_of(group: &str, index: usize) -> usize {
    let offset = match group {
        "git-staged" => 0,
        "git-changed" => MAX_FILES_SHOWN + 1,
        _ => (MAX_FILES_SHOWN + 1) * 2,
    };
    offset + index
}

fn lane_x(lane: usize, bounds: &Bounds<Pixels>) -> Pixels {
    bounds.left() + px(LANE_WIDTH * lane as f32 + LANE_WIDTH / 2. + 4.)
}

fn lane_color(lane: usize) -> gpui::Hsla {
    let colors = lane_colors();
    theme::color(colors[lane % colors.len()])
}

fn paint_graph_row(row: &GraphRow, bounds: Bounds<Pixels>, window: &mut Window) {
    let (top, bottom) = (bounds.top(), bounds.bottom());
    let middle = top + bounds.size.height / 2.;
    let shown = |lane: &usize| *lane < MAX_LANES_SHOWN;
    let dot = point(lane_x(row.column, &bounds), middle);
    let mut line = |from: gpui::Point<Pixels>, to: gpui::Point<Pixels>, lane: usize| {
        let mut path = PathBuilder::stroke(px(1.5));
        path.move_to(from);
        path.line_to(to);
        if let Ok(path) = path.build() {
            window.paint_path(path, lane_color(lane));
        }
    };
    for lane in row.through.iter().filter(|lane| shown(lane)) {
        let x = lane_x(*lane, &bounds);
        line(point(x, top), point(x, bottom), *lane);
    }
    if row.column < MAX_LANES_SHOWN {
        for lane in row.incoming.iter().filter(|lane| shown(lane)) {
            line(point(lane_x(*lane, &bounds), top), dot, *lane);
        }
        for lane in row.outgoing.iter().filter(|lane| shown(lane)) {
            line(dot, point(lane_x(*lane, &bounds), bottom), *lane);
        }
        let radius = px(3.5);
        let corner = point(dot.x - radius, dot.y - radius);
        window.paint_quad(fill(Bounds::new(corner, size(radius * 2., radius * 2.)), lane_color(row.column)).corner_radii(radius));
    }
}

impl Render for GitPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = div().flex().flex_col().size_full();
        let failed = self.error.is_some() || self.read_error.is_some();
        let error = self.error.clone().or_else(|| self.read_error.clone()).map(|error| {
            div()
                .flex_none()
                .max_h(px(120.))
                .overflow_hidden()
                .p(px(8.))
                .bg(theme::color(theme::palette().error_panel))
                .text_size(px(12.))
                .child(error)
        });
        match &self.state {
            RepoState::Unknown => panel
                .when(!failed, |panel| panel.child(self.render_message("Reading the repository…", None)))
                .children(error)
                .into_any_element(),
            RepoState::NoProject => panel.child(self.render_message("Open a folder to start.", None)).into_any_element(),
            RepoState::GitMissing => {
                let message = match (self.installing_git, cfg!(windows)) {
                    (true, true) => "Installing git for you alone, without an administrator. Takes a minute. This panel continues on its own.",
                    (true, false) => "Click Install in the dialog from Apple. Its developer tools bring git and take a few minutes. This panel continues on its own.",
                    (false, true) => "Git keeps the history of your project and puts it on GitHub. Set up installs the official Git for Windows (about 40 MB).",
                    (false, false) => "Git keeps the history of your project and puts it on GitHub. On a Mac it comes with Apple's developer tools (about 2 GB).",
                };
                let button = (!self.installing_git).then(|| ("Set up git", self.primary_button("git-install", cx, |this, cx| this.install_git(cx))));
                panel.child(self.render_message(message, button)).children(error).into_any_element()
            }
            RepoState::NoRepository => {
                let button = div()
                    .id("git-init")
                    .flex_none()
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(4.))
                    .text_center()
                    .cursor_pointer()
                    .bg(theme::color(theme::palette().accent))
                    .text_color(theme::color(theme::palette().on_accent))
                    .font_weight(FontWeight::SEMIBOLD)
                    .on_click(cx.listener(|this, _, _, cx| this.init(cx)));
                panel
                    .child(self.render_message("This folder is not a Git repository.", Some(("Initialize repository", button))))
                    .children(error)
                    .into_any_element()
            }
            RepoState::Ready(_) => panel
                // The commit box is the only thing that takes focus here.
                .on_action(cx.listener(|this, _: &Recompile, _, cx| this.commit(cx)))
                .child(self.render_head(cx))
                .children(error)
                .when(!self.has_remote, |panel| {
                    let button = self.primary_button("git-publish", cx, |this, cx| this.publish(cx));
                    panel.child(self.render_message(if cfg!(windows) { "This project is only on your PC. Keep a private copy on GitHub, also to work on it with others." } else { "This project is only on your Mac. Keep a private copy on GitHub, also to work on it with others." }, Some(("Put it on GitHub", button))))
                })
                .child(self.render_changes(cx))
                .child(self.render_commit_box(cx))
                .child(self.render_history(cx))
                .into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watcher_skips_build_output_and_git_internals() {
        assert!(is_watched_path(Path::new("/p/main.tex")));
        assert!(is_watched_path(Path::new("/p/.git/HEAD")));
        assert!(is_watched_path(Path::new("/p/.git/index")));
        assert!(is_watched_path(Path::new("/p/.git/refs/heads/main")));
        assert!(is_watched_path(Path::new("/p/.git/packed-refs")));
        assert!(!is_watched_path(Path::new("/p/.git/index.lock")));
        assert!(!is_watched_path(Path::new("/p/.git/refs/heads/main.lock")));
        assert!(!is_watched_path(Path::new("/p/.git/objects/ab/cd")));
        assert!(!is_watched_path(Path::new("/p/.git")));
        assert!(!is_watched_path(Path::new("/p/.build/main.pdf")));
        assert!(!is_watched_path(Path::new("/p/.export-a1B2c3")));
    }

    #[test]
    fn paths_split_into_directory_and_name() {
        assert_eq!(split_path("a/b/c.tex"), ("a/b".to_string(), "c.tex".to_string()));
        assert_eq!(split_path("c.tex"), (String::new(), "c.tex".to_string()));
    }
}
