//! A talk on two screens. The audience sees the slide full screen on one, the
//! speaker the slide, the next one, the notes, the clock and the time spoken on
//! the other. Both windows show the same `Talk`, and "Swap screens" only trades
//! what each of them shows.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui::{
    App, Context, Entity, EventEmitter, Subscription, Task, WeakEntity, Window, div, prelude::*, px, rgba,
};

use crate::{
    actions,
    pdf_view::{Half, PdfView, PdfViewEvent},
    platform, storage, theme,
    workspace::Workspace,
};

const BACKGROUND: u32 = 0x161616ff;
const PANEL: u32 = 0x222222ff;
const TEXT: u32 = 0xf2f2f2ff;
const MUTED: u32 = 0x9a9a9aff;
pub const BLACK: u32 = 0x000000ff;
pub const WHITE: u32 = 0xffffffff;
/// How many documents remember the slide their last talk ended on.
const REMEMBERED_TALKS: usize = 200;

/// What a talk knows of each page of the deck.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slides {
    /// The speaker's notes of each page.
    pub notes: Vec<String>,
    /// The slide each page belongs to, counted from 0: the overlays of a
    /// Beamer frame are one slide. Empty when every page is a slide.
    pub frames: Vec<usize>,
}

impl Slides {
    /// Pages of the same frame in a row are one slide; a page whose frame is
    /// unknown is a slide of its own.
    pub fn from_pages<K: PartialEq>(pages: Vec<(Option<K>, String)>) -> Self {
        let mut frames = Vec::with_capacity(pages.len());
        let mut notes = Vec::with_capacity(pages.len());
        let mut previous: Option<K> = None;
        for (frame, note) in pages {
            let same = frame.is_some() && frame == previous;
            let slide = match frames.last() {
                Some(&last) if same => last,
                Some(&last) => last + 1,
                None => 0,
            };
            frames.push(slide);
            notes.push(note);
            previous = frame;
        }
        Self { notes, frames }
    }
}

/// Which slide a page is and which of its steps, both counted from 1, with
/// how many slides there are and how many steps this slide has.
pub fn slide_of(frames: &[usize], page: usize, pages: usize) -> (usize, usize, usize, usize) {
    if frames.len() != pages || page >= pages {
        return (page + 1, pages, 1, 1);
    }
    let slide = frames[page];
    let first = frames.iter().position(|&frame| frame == slide).unwrap_or(page);
    let steps = frames.iter().filter(|&&frame| frame == slide).count();
    (slide + 1, frames.last().map_or(pages, |last| last + 1), page - first + 1, steps)
}

pub enum TalkEvent {
    /// The talk went to this slide.
    Turned(usize),
}

pub struct Talk {
    /// The slide as the speaker sees it.
    current: Entity<PdfView>,
    next: Entity<PdfView>,
    /// The right half of a page from Beamer's notes on a second screen.
    notes_page: Entity<PdfView>,
    /// The slide as the audience sees it.
    screen: Entity<PdfView>,
    page: usize,
    slides: Slides,
    started: Instant,
    /// How long the talk may take, kept per document; `None` for no countdown.
    target: Option<u32>,
    document: Option<PathBuf>,
    blank: Option<u32>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<TalkEvent> for Talk {}

impl Talk {
    pub fn new(pdf: PathBuf, page: usize, slides: Slides, document: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let view = |passive: bool, half: Half, page: usize, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut view = PdfView::new(cx);
                view.set_frames(slides.frames.clone());
                view.set_passive(passive);
                view.set_presenting(true, cx);
                view.set_half(half, cx);
                view.go_to_page(page, cx);
                view.load_file(pdf.clone(), cx);
                view
            })
        };
        let current = view(false, Half::Whole, page, cx);
        let next = view(true, Half::Whole, page + 1, cx);
        let notes_page = view(true, Half::Right, page, cx);
        let screen = view(false, Half::Whole, page, cx);
        let follow = |from: &Entity<PdfView>, other: Entity<PdfView>, cx: &mut Context<Self>| {
            cx.subscribe(from, move |this, _, event, cx| match event {
                PdfViewEvent::SlideTurned(page) => this.go(*page, cx),
                PdfViewEvent::Pointer(laser) => other.update(cx, |view, cx| view.set_laser(*laser, cx)),
                _ => {}
            })
        };
        let subscriptions = vec![follow(&current, screen.clone(), cx), follow(&screen, current.clone(), cx)];
        let target = document.as_deref().and_then(remembered_minutes);
        Self { current, next, notes_page, screen, page, slides, started: Instant::now(), target, document, blank: None, _subscriptions: subscriptions }
    }

    pub fn page(&self) -> usize {
        self.page
    }

    /// Every screen goes to the slide, the next one shows what follows.
    pub fn go(&mut self, page: usize, cx: &mut Context<Self>) {
        self.page = page;
        for view in [&self.current, &self.screen, &self.notes_page] {
            view.update(cx, |view, cx| view.go_to_page(page, cx));
        }
        self.next.update(cx, |view, cx| view.go_to_page(page + 1, cx));
        cx.emit(TalkEvent::Turned(page));
        cx.notify();
    }

    /// A new build of the deck while the talk goes on.
    pub fn reload(&mut self, pdf: PathBuf, slides: Slides, cx: &mut Context<Self>) {
        for view in [&self.current, &self.next, &self.notes_page, &self.screen] {
            view.update(cx, |view, cx| {
                view.set_frames(slides.frames.clone());
                view.load_file(pdf.clone(), cx);
            });
        }
        self.slides = slides;
        cx.notify();
    }

    fn toggle_blank(&mut self, color: u32, cx: &mut Context<Self>) {
        self.blank = if self.blank == Some(color) { None } else { Some(color) };
        let blank = self.blank;
        self.screen.update(cx, |view, cx| view.set_blank(blank, cx));
        cx.notify();
    }

    fn reset_timer(&mut self, cx: &mut Context<Self>) {
        self.started = Instant::now();
        cx.notify();
    }

    /// Five minutes more or less for the talk; at zero the countdown goes.
    fn change_countdown(&mut self, longer: bool, cx: &mut Context<Self>) {
        let minutes = self.target.unwrap_or(0);
        let minutes = if longer { (minutes + 5).min(600) } else { minutes.saturating_sub(5) };
        self.target = (minutes > 0).then_some(minutes);
        if let Some(document) = &self.document {
            remember_minutes(document, self.target);
        }
        cx.notify();
    }
}

/// One of the two windows of a talk, which shows either side.
pub struct TalkWindow {
    talk: Entity<Talk>,
    presenter: bool,
    workspace: WeakEntity<Workspace>,
    _tick: Task<()>,
    _observe: Vec<Subscription>,
}

impl TalkWindow {
    pub fn new(talk: Entity<Talk>, presenter: bool, workspace: WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The speaker's slide toggles the laser on its own: its chip shows at once.
        let current = talk.read(cx).current.clone();
        let mut laser = current.read(cx).laser_mode();
        let observe = vec![
            cx.observe(&talk, |_, _, cx| cx.notify()),
            cx.observe(&current, move |_, current, cx| {
                let now = current.read(cx).laser_mode();
                if now != laser {
                    laser = now;
                    cx.notify();
                }
            }),
        ];
        // The clock and the time spoken: one redraw a second, and only while the talk lasts.
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let shown = this.update(cx, |this, cx| {
                    if this.presenter {
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    return;
                }
            }
        });
        let this = Self { talk, presenter, workspace, _tick: tick, _observe: observe };
        this.focus_slide(window, cx);
        this
    }

    fn slide(&self, cx: &App) -> Entity<PdfView> {
        let talk = self.talk.read(cx);
        if self.presenter { talk.current.clone() } else { talk.screen.clone() }
    }

    fn focus_slide(&self, window: &mut Window, cx: &mut App) {
        let focus = self.slide(cx).read(cx).focus_handle();
        window.focus(&focus, cx);
    }

    pub fn is_presenter(&self) -> bool {
        self.presenter
    }

    pub fn set_presenter(&mut self, presenter: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.presenter = presenter;
        self.focus_slide(window, cx);
        if presenter {
            window.activate_window();
        }
        cx.notify();
    }

    /// Asks the workspace, once this window is no longer being updated, as
    /// ending or swapping touches both windows.
    fn tell_workspace(&self, cx: &mut Context<Self>, act: impl FnOnce(&mut Workspace, &mut Context<Workspace>) + 'static) {
        let workspace = self.workspace.clone();
        cx.defer(move |cx| {
            workspace.update(cx, act).ok();
        });
    }

    fn render_presenter(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let talk = self.talk.read(cx);
        let current = talk.current.read(cx);
        let count = current.page_count();
        let notes_beside = current.notes_beside();
        let laser = current.laser_mode();
        let page = talk.page.min(count.saturating_sub(1));
        let elapsed = talk.started.elapsed().as_secs();
        // Only the speaker sees the countdown: amber from five minutes before
        // the end, red once the time is over.
        let countdown = talk.target.map(|minutes| {
            let (text, urgency) = countdown_text(minutes, elapsed);
            let palette = theme::palette();
            let color = match urgency {
                Urgency::Calm => None,
                Urgency::Soon => Some(palette.warning),
                Urgency::Over => Some(palette.error),
            };
            div().map(|element| match color {
                Some(color) => element.text_color(theme::color(color)),
                None => element,
            })
            .child(text)
        });
        let (hour, minute) = platform::clock();
        let notes = talk.slides.notes.get(page).cloned().unwrap_or_default();
        let (slide, slides, step, steps) = slide_of(&talk.slides.frames, page, count);
        let last = page + 1 >= count;
        let blank = talk.blank;
        let label = |text: &'static str| div().text_size(px(13.)).text_color(rgba(MUTED)).child(text);
        let chip = |text: &'static str| {
            div().px(px(10.)).py(px(3.)).rounded(px(5.)).bg(theme::color(theme::palette().warning)).text_color(theme::color(theme::palette().on_warning)).child(text)
        };
        let button = |id: &'static str, text: &'static str| {
            div()
                .id(id)
                .px(px(12.))
                .py(px(5.))
                .rounded(px(6.))
                .bg(rgba(PANEL))
                .cursor_pointer()
                .hover(|style| style.bg(rgba(0x333333ff)))
                .child(text)
        };
        let notes_panel = if notes_beside {
            div().flex_1().min_h_0().child(talk.notes_page.clone()).into_any_element()
        } else if notes.is_empty() {
            div().text_color(rgba(MUTED)).child("No notes for this slide.").into_any_element()
        } else {
            div()
                .id("notes")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .text_size(px(22.))
                .line_height(px(32.))
                .whitespace_normal()
                .children(notes.lines().map(|line| div().min_h(px(32.)).child(line.to_string())).collect::<Vec<_>>())
                .into_any_element()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(16.))
            .p(px(20.))
            .bg(rgba(BACKGROUND))
            .text_color(rgba(TEXT))
            .child(
                // On a small screen the buttons go to a second row rather
                // than past the edge, where End presentation could not be reached.
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .items_center()
                    .gap_x(px(24.))
                    .gap_y(px(8.))
                    .text_size(px(24.))
                    .child(format!("{hour:02}:{minute:02}"))
                    .child(div().text_color(rgba(MUTED)).child(format!(
                        "{}:{:02}:{:02}",
                        elapsed / 3600,
                        elapsed / 60 % 60,
                        elapsed % 60
                    )))
                    .children(countdown)
                    .child(format!("Slide {slide} of {slides}"))
                    .when(steps > 1, |element| element.child(div().text_color(rgba(MUTED)).child(format!("Step {step} of {steps}"))))
                    .when(blank == Some(BLACK), |element| element.child(chip("Black screen")))
                    .when(blank == Some(WHITE), |element| element.child(chip("White screen")))
                    .when(laser, |element| element.child(chip("Laser pointer")))
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(px(8.))
                            .text_size(px(14.))
                            .child(button("countdown-shorter", "-5 min").on_click(cx.listener(|this, _, _, cx| {
                                this.talk.update(cx, |talk, cx| talk.change_countdown(false, cx));
                            })))
                            .child(button("countdown-longer", "+5 min").on_click(cx.listener(|this, _, _, cx| {
                                this.talk.update(cx, |talk, cx| talk.change_countdown(true, cx));
                            })))
                            .child(button("reset-timer", "Reset timer").on_click(cx.listener(|this, _, _, cx| {
                                this.talk.update(cx, |talk, cx| talk.reset_timer(cx));
                            })))
                            .child(button("swap-screens", "Swap screens").on_click(cx.listener(|this, _, _, cx| {
                                this.tell_workspace(cx, |workspace, cx| workspace.swap_talk(cx));
                            })))
                            .child(button("end-talk", "End presentation").on_click(cx.listener(|this, _, _, cx| {
                                this.tell_workspace(cx, |workspace, cx| workspace.end_talk(cx));
                            }))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(20.))
                    .child(div().flex().flex_col().gap(px(6.)).flex_basis(gpui::relative(0.62)).min_w_0().child(label("Now")).child(
                        div().flex_1().min_h_0().bg(gpui::black()).child(talk.current.clone()),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .flex_1()
                            .min_w_0()
                            .child(label("Next"))
                            .child(div().h(gpui::relative(0.4)).flex_none().bg(gpui::black()).map(|element| {
                                if last {
                                    element.flex().items_center().justify_center().text_color(rgba(MUTED)).child("End of the slides")
                                } else {
                                    element.child(talk.next.clone())
                                }
                            }))
                            .child(label("Notes"))
                            .child(div().flex().flex_col().flex_1().min_h_0().p(px(12.)).rounded(px(6.)).bg(rgba(PANEL)).child(notes_panel)),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(rgba(MUTED))
                    .child("Space or arrows turn, a number and Enter jumps, G shows all slides, B or W blanks, L points, T resets the timer, + and - set a countdown, Esc ends."),
            )
    }
}

impl Render for TalkWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .size_full()
            .on_action(cx.listener(|this, _: &actions::BlackScreen, _, cx| this.talk.update(cx, |talk, cx| talk.toggle_blank(BLACK, cx))))
            .on_action(cx.listener(|this, _: &actions::WhiteScreen, _, cx| this.talk.update(cx, |talk, cx| talk.toggle_blank(WHITE, cx))))
            .on_action(cx.listener(|this, _: &actions::ResetTimer, _, cx| this.talk.update(cx, |talk, cx| talk.reset_timer(cx))))
            .on_action(cx.listener(|this, _: &actions::CountdownLonger, _, cx| this.talk.update(cx, |talk, cx| talk.change_countdown(true, cx))))
            .on_action(cx.listener(|this, _: &actions::CountdownShorter, _, cx| this.talk.update(cx, |talk, cx| talk.change_countdown(false, cx))))
            .on_action(cx.listener(|this, _: &actions::SwapScreens, _, cx| this.tell_workspace(cx, |workspace, cx| workspace.swap_talk(cx))))
            .on_action(cx.listener(|this, _: &actions::ExitPresentation, _, cx| this.tell_workspace(cx, |workspace, cx| workspace.end_talk(cx))));
        if self.presenter {
            root.child(self.render_presenter(cx))
        } else {
            root.bg(gpui::black()).child(self.talk.read(cx).screen.clone())
        }
    }
}

#[derive(Debug, PartialEq)]
enum Urgency {
    Calm,
    Soon,
    Over,
}

/// The countdown as the speaker reads it: the time left, and how urgent it is.
fn countdown_text(minutes: u32, elapsed: u64) -> (String, Urgency) {
    let left = i64::from(minutes) * 60 - elapsed as i64;
    let clock = |seconds: i64| format!("{}:{:02}", seconds / 60, seconds % 60);
    match left {
        ..=0 => (format!("Over {}", clock(-left)), Urgency::Over),
        1..=300 => (format!("Left {}", clock(left)), Urgency::Soon),
        _ => (format!("Left {}", clock(left)), Urgency::Calm),
    }
}

fn remembered_file() -> Option<PathBuf> {
    Some(storage::data_dir()?.join("talks.json"))
}

/// A remembered talk: the document, the slide it ended on, and its countdown.
type Remembered = (PathBuf, usize, Option<u32>);

fn remembered_talks() -> Vec<Remembered> {
    let Some(bytes) = remembered_file().and_then(|file| std::fs::read(file).ok()) else {
        return Vec::new();
    };
    serde_json::from_slice::<Vec<Remembered>>(&bytes)
        .or_else(|_| serde_json::from_slice::<Vec<(PathBuf, usize)>>(&bytes).map(|old| old.into_iter().map(|(path, page)| (path, page, None)).collect()))
        .unwrap_or_default()
}

fn remembered(document: &Path) -> Option<Remembered> {
    remembered_talks().into_iter().find(|(path, _, _)| path == document)
}

/// The slide the last talk of a document ended on.
pub fn remembered_slide(document: &Path) -> Option<usize> {
    remembered(document).map(|(_, page, _)| page)
}

fn remembered_minutes(document: &Path) -> Option<u32> {
    remembered(document).and_then(|(_, _, minutes)| minutes)
}

/// Keeps the slide a talk ended on, the most recent talks first.
pub fn remember_slide(document: &Path, page: usize) {
    let minutes = remembered_minutes(document);
    remember(document, page, minutes);
}

fn remember_minutes(document: &Path, minutes: Option<u32>) {
    let page = remembered_slide(document).unwrap_or(0);
    remember(document, page, minutes);
}

fn remember(document: &Path, page: usize, minutes: Option<u32>) {
    let Some(file) = remembered_file() else {
        return;
    };
    let mut talks = remembered_talks();
    talks.retain(|(path, _, _)| path != document);
    talks.insert(0, (document.to_path_buf(), page, minutes));
    talks.truncate(REMEMBERED_TALKS);
    if let Ok(json) = serde_json::to_vec(&talks) {
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        std::fs::write(file, json).ok();
    }
}

#[cfg(test)]
mod countdown_tests {
    use super::*;

    #[test]
    fn overlays_of_a_frame_are_one_slide() {
        let pages = vec![(Some(1), String::new()), (Some(5), "a".into()), (Some(5), "a".into()), (None, String::new()), (None, String::new()), (Some(9), String::new())];
        let slides = Slides::from_pages(pages);
        assert_eq!(slides.frames, vec![0, 1, 1, 2, 3, 4]);
        assert_eq!(slide_of(&slides.frames, 2, 6), (2, 5, 2, 2));
        assert_eq!(slide_of(&slides.frames, 0, 6), (1, 5, 1, 1));
        // Without frames every page is a slide.
        assert_eq!(slide_of(&[], 3, 6), (4, 6, 1, 1));
    }

    #[test]
    fn countdown_turns_amber_then_red() {
        assert_eq!(countdown_text(20, 0), ("Left 20:00".into(), Urgency::Calm));
        assert_eq!(countdown_text(20, 15 * 60), ("Left 5:00".into(), Urgency::Soon));
        assert_eq!(countdown_text(20, 20 * 60), ("Over 0:00".into(), Urgency::Over));
        assert_eq!(countdown_text(20, 21 * 60 + 5), ("Over 1:05".into(), Urgency::Over));
    }

    #[test]
    fn talks_from_before_the_countdown_still_read() {
        let old = br#"[["/a.tex",4]]"#;
        let read = serde_json::from_slice::<Vec<Remembered>>(old)
            .or_else(|_| serde_json::from_slice::<Vec<(PathBuf, usize)>>(old).map(|old| old.into_iter().map(|(path, page)| (path, page, None)).collect()))
            .unwrap();
        assert_eq!(read, vec![(PathBuf::from("/a.tex"), 4, None)]);
    }
}
