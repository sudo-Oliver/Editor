# Slides: what the editor needs for building lectures (Beamer, Typst, Markdown)

## Status (2026-12-03)
All phases are built on `feat/slides`. Phase 3 became Slidev instead of
Pandoc (2026-12-04). Untested by hand: two screens. See the slides section of `docs/notes/README.md`.

## Context
The user wants to know which pieces are missing for a seamless experience
when building slides in the editor, for example LaTeX lecture slides.

The editor already writes LaTeX, Typst and Markdown. It also has a basic
presentation mode that shows one PDF page full screen in the main window
(`workspace.rs:3158`, `pdf_view.rs:314`).

An analysis found that there is nothing slide-specific beyond that. This
plan lists the gaps by priority. It is meant as a feature branch (`feat/slides`) for after v0.1.0,
since the notes say "No new features" until the Windows release.

## What exists (reuse)
- **Presentation mode:**
  - Actions: `StartPresentation`/`ExitPresentation` (`actions.rs:110`), keys j/k, space, arrows, PageUp/PageDown and Esc (`actions.rs:245`).
  - `PresentState` (`workspace.rs:209`), with an exit button that fades.
  - `pdf_view.rs`: `set_presenting`, `turn_slide`, `prepare_slide`, `fit_page` (letterbox) and the wheel turning slides.
- **Forward search and auto-follow:** `workspace.rs:2952-3017`, `pdf_view.rs:352 reveal/follow`.
- **Fast pdfLaTeX:** a precompiled preamble (`crates/build/src/preamble.rs`) and while-typing builds (`config.rs:50`).
- **Outline:** `crates/editor_core/src/syntax.rs:180` `latex_heading`, `:262` Typst headings.
- **Completions:** `completion.rs:288` `LATEX_COMMANDS`, `:377` `LATEX_ENVIRONMENTS`. Package commands are read from `.sty` files (`package_commands.rs:132`).
- **Templates:** `projects.rs:318` (Empty LaTeX, Empty Typst, Empty project).
- **gpui multi-display:** `cx.displays()` plus `WindowOptions.display_id`, for a second window on the projector.

## How slides differ from papers (from the user's analysis)
Slide building is a visual and iterative loop:
- **Very short cycles.** People check every box, column and figure height after 2 or 3 lines.
- **Hard frames.** A frame does not break onto a new slide; overfull content is cut off at the bottom, silently.
- **Overlays.** One frame often gives 5 to 10 PDF pages, so a 40-slide lecture has about 150 pages. A full rebuild for each layout check is the bottleneck.
- **Typical errors:**
  - an `Overfull \vbox` (text runs out of the slide);
  - code in a frame without `[fragile]`, which gives cryptic errors;
  - SyncTeX landing on an intermediate overlay page instead of the finished slide.
- **Structure.** One file per lecture unit, plus a shared university theme folder (`beamertheme*.sty`, logos) used by many decks.

So Phase 1 is ordered by these pain points: the fast loop first, then the checks, then comfort.

## Phase 1: writing slides (the core experience)
0. **Build only the frame being edited (the biggest win).**
   - While typing in a deck, compile a temporary document of preamble plus the frame under the cursor in `.build/frame/`. It uses the cached preamble format (`preamble.rs`), so it takes milliseconds instead of seconds for 150 pages.
   - The slide view shows that frame's pages, all overlay steps, with the final one by default.
   - The full deck builds on save, or when the cursor leaves the frame after a change.
   - `\ref` to other frames may show `??` in the frame preview. Feed it the last full build's `.aux` so references resolve.
   - Typst: its compile is incremental and fast already; measure, and only add a frame-only path if a 60-slide deck is slow.
   - Change: `crates/build/src/runner.rs` (frame job), `workspace.rs` (trigger, which PDF to show).
0b. **Slide overflow check.**
   - Map `Overfull \vbox (…pt too high)` from the log to its frame. Show it as a diagnostic on the frame line ("Slide 12 runs 14 pt past the bottom") and as a red edge on that slide in the PDF.
   - Beamer clips silently, so this warning is the only way to see it.
   - Change: the log parser in `crates/build`, `problems.rs`, `pdf_view.rs`.
0c. **`[fragile]` lint with a one-click fix.**
   - Flag `lstlisting`, `minted`, `verbatim` or `\verb` inside a frame without `[fragile]`, before compiling, in the editor's own checks.
   - The fix adds `[fragile]` only when the user clicks it (the rule: never rewrite user text unasked).
   - Also explain TeX's cryptic error for this case in `DiagnosticInfo.explanation`.
0d. **A shared theme folder.**
   - A project setting "Extra TeX folder", such as `../lecture-theme`, is added to `TEXINPUTS` for builds.
   - This lets every lecture deck use the shared `beamertheme*.sty` and logos without copying them.
   - It is stored in the project's `.editor` config with a relative path, so it survives git.

1. **Outline knows slides.**
   - LaTeX: `\begin{frame}{Title}`, `\begin{frame}[opts]{Title}`, `\frametitle{…}`, and a frame without a title shows as "Slide n". Sections stay the parents.
   - Typst: `#slide[...]` / `#slide(title: …)` and `== ` headings, which already work.
   - Clicking an entry jumps to the source and to its PDF page.
   - Change: `syntax.rs latex_heading` and the Typst counterpart, plus outline tests.
2. **The PDF follows the slide being edited.**
   - When the document is a slide deck (`\documentclass{beamer}` or a Typst `presentation-*` page), the PDF panel switches to "slide view".
   - Slide view shows one page at a time, fitted (reuse `fit_page`), and turns with the cursor through SyncTeX.
   - Overlays: `\pause` makes several pages per frame, so show the **last** page of the frame (the full slide). SyncTeX returns the frame's pages; take the highest.
   - A toolbar toggle switches between "Slides" and "Scroll". The choice is per document type, with no new setting.
   - Change: `pdf_view.rs` (single-page mode outside presenting), `workspace.rs forward_search`/auto-follow.
3. **Beamer completions and snippets.**
   - Environments: `frame`, `block`, `alertblock`, `exampleblock`, `columns`/`column`, `overlayarea`.
   - Commands: `\frametitle`, `\framesubtitle`, `\pause`, `\only<>`, `\uncover<>`, `\onslide<>`, `\visible<>`, `\alert`, `\usetheme`, `\usecolortheme`, `\usefonttheme`, `\titlepage`, `\tableofcontents[currentsection]`, `\note`, `\AtBeginSection`.
   - Overlay specs: completing `<` gives `<2->`, `<+->`.
   - Also read commands from `.cls` files (beamer.cls) in `package_commands.rs`.
4. **Missing-package hints know Beamer.** It becomes a known class, so themes and `\usetheme{…}` get checked (`crates/build/src/packages.rs:350`).
5. **Templates** in "New project":
   - **LaTeX slides:** Beamer 16:9 with title, outline, section and a frame with columns and a figure. It uses only packages in TeX Live / MacTeX basic.
   - **Typst slides:** plain Typst (`#set page(paper: "presentation-16-9")` plus a small `slide` function in the template). No package from Typst Universe, so it works offline the first time.
6. **Build speed for decks.**
   - Measure a 60-frame lecture with images.
   - If it is slow:
     - check that the preamble format covers beamer;
     - while typing, skip the reruns that are only needed for the navigation symbols and table of contents (rerun once on save);
     - never cancel a running build mid-write.

## Phase 2: presenting a lecture
7. **Presenter view on two screens.**
   - When a second display exists, Start presentation opens a full-screen audience window on it.
   - The main window becomes the presenter view: current slide, next slide (the next *frame*, skipping overlays when useful), notes, a clock and an elapsed timer, slide n/N.
   - On one screen it behaves as today.
   - "Swap screens" button.
   - Uses `cx.displays()` and `WindowOptions.display_id`.
8. **Notes.**
   - Beamer `\note{…}` with `\setbeameroption{show notes on second screen=right}` gives double-width pages. Detect them by aspect ratio, show the left half to the audience and the right half as notes.
   - Without that option, show `\note` text taken from the source of the frame (via SyncTeX page to source line), as plain text.
   - Typst: a `#note[…]` convention in the template, read the same way from the source.
   - No new crates.
9. **Talk controls.**
   - Home/End.
   - Number plus Enter goes to a slide.
   - `B`/`W` black or white screen.
   - Click advances (with a link click taking priority).
   - `G` or Tab: a slide overview grid of thumbnails, rendered lazily.
   - Laser pointer: hold `L` or the mouse shows a red dot on the audience screen.
   - Timer reset with `T`.
   - Links inside the PDF work while presenting (backup slides, `\hyperlink`). Today `page_point` returns None.
10. **Handout without touching the source.**
    - Export > "Handout (PDF)" compiles a copy with `\PassOptionsToClass{handout}{beamer}` placed before `\input{main}` into the `.build` folder.
    - Output: `main-handout.pdf`.
    - The user's file never changes (rule: never rewrite user text).
11. **Resume where you stopped.** Remember the last presented slide per document (already partly there: `present_page`).

## Phase 3 (optional): Markdown slides
12. A Markdown file with front matter `slides: true` (or `---` slide breaks) builds with pandoc into Beamer (`-t beamer`) when LaTeX is installed, or into the same Typst slide template. It also gets Present. Skip it if no one asks.

## Phase 4: override, comfort, lectures (branch `feat/slides-2`, 2026-12-04)

Plan in full: the session plan "Slides: manual override, safer detection,
writing comfort, lecture notes". Done:

- View > Document type (Automatic, Slides, Text), saved per file in
  `.editor.toml` `[modes]`; a one-time question when a text PDF has only
  slide pages.
- Detection: Beamer wrapper classes, `ltx-talk`, `touying-*`/`polylux-*`,
  local Typst templates one level deep.
- F5 presents any PDF, Shift+F5 rehearses on one screen.
- Countdown in the presenter window only (+ and -), kept per document in
  `talks.json`, amber at five minutes, red at zero.
- Slide pictures in the outline for Slidev, Touying and plain Typst decks.
- Script (PDF) and lecture templates for LaTeX and Typst.
- Slide pictures in the outline; a frame-only build keeps the others.
- New, duplicate, move slide and aspect ratio (`build::slides`) for Beamer,
  Touying, Typst `#slide`, plain Typst with `#pagebreak()`, Slidev.
- Rule: every slide command, menu entry and palette group shows only for a
  deck. A paper sees none of it.

Left out on purpose: "Build this lecture" (only if a full build of a
lecture course takes over 3 s), slide snippets for Typst and Slidev.

## Out of scope
- Embedded video and audio.
- Animations beyond overlays.
- PowerPoint export.
- Slide design tools (WYSIWYG).
- Cloud sync of talks.

## Critical files
- `crates/editor_core/src/syntax.rs`: frame and slide outline.
- `crates/app/src/pdf_view.rs`: slide view, overview grid, links while presenting, note splitting.
- `crates/app/src/workspace.rs`: presenter and audience windows, forward search in slide view, controls.
- `crates/app/src/actions.rs`, `shortcuts.rs`: new keys.
- `crates/app/src/completion.rs`, `snippets.rs`, `package_commands.rs`: Beamer.
- `crates/build/src/packages.rs`, `runner.rs`: Beamer hints, handout build.
- `crates/app/src/projects.rs`: two templates.
- `crates/app/src/export.rs`: handout.
- `docs/guide.md`: a "Slides" section. `docs/windows-test.md`: present on two screens.

## Verification
- **Unit tests:**
  - frame extraction for the frame-only build (nested environments, `[fragile]`, `\againframe`), with frame preview time vs full deck measured;
  - overfull vbox mapped to its frame;
  - fragile lint and its fix;
  - TEXINPUTS from the project setting;
  - frame outline (titles, options, untitled, `\frametitle`);
  - overlay pages pick the last;
  - note-page split detection;
  - `.cls` command reading;
  - handout build leaves the source byte-identical.
- **Live with the editor MCP** (`--features addons,automation`):
  - a new LaTeX slides project compiles first time;
  - the outline lists frames;
  - moving the cursor turns the PDF to the right slide;
  - completions for `\only<`;
  - Present on one screen with the B, number-jump and overview keys;
  - handout export.
- **Two screens:** test by hand with an external display or a projector, and on Windows later.
- **Performance:**
  - 60-frame deck build time before and after;
  - idle CPU 0% while the presenter view is open (the timer redraws once a second only while presenting);
  - the overview grid renders thumbnails lazily.
