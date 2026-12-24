# Working notes

What used to live only in Claude's memory on the Mac: the rules for this
project, where each piece of work stands, and the plans behind it. Read this
first in a new session, on any machine.

## Current priority (2026-11-24)

No new features. The one goal before the first release (v0.1.0) is a
Windows version that works perfectly and matches the Mac app. Work happens
on the Windows PC from now on; test with [../windows-test.md](../windows-test.md).

v0.1.0 shipped without add-ons. v0.2.0 (2026-12-24) ships add-ons, the
Zotero add-on in the catalog, slides and presenting, and the Windows fixes;
0.1.0 finds it through the update bar (dmg, setup.exe or `brew upgrade`). Since 2026-12-13 the `addons` cargo feature
of `crates/app` is on by default, so the next release has the Add-ons panel,
the catalog and the Zotero add-on.

Windows work (branch `fix/windows-parity`, 2026-11-25): saving, the VC++
runtime, git setup, Typst, title bar clicks, Ctrl shortcuts in vim and the
wording are fixed. The complete LaTeX on Windows is TeX Live, installed by
the setup for the user alone (`%LOCALAPPDATA%\Programs\TeXLive`), as MacTeX
is TeX Live on the Mac. MiKTeX was tried and dropped: no Perl for latexmk,
other logs, package dialogs, a package database that broke under two writers.

Open for the next session on the Mac:

- **Setup and other LaTeX (branch `fix/setup-existing-latex`, 2026-12-07).**
  Only the complete TeX counts as complete: MacTeX on the Mac, TeX Live on
  Windows (`build::tex_bin`). It always wins over any other TeX on the
  `PATH`. The setup recommends it, but the user chooses: complete, Tectonic,
  or keep the TeX already there (BasicTeX, MiKTeX, TinyTeX), each other
  choice with a warning that documents can fail for missing packages. The
  setup lists other TeX found (`other_tex.rs`); with MacTeX chosen it removes
  BasicTeX first in the same password dialog, since MacTeX.pkg will not
  install beside it. TeX Live on Windows leaves the `PATH` alone when MiKTeX
  or TinyTeX is there. Done names the TeX that compiled the test. Test by
  hand: Mac with `brew install --cask basictex`, Windows with MiKTeX.

## Windows check of the work since v0.1.0 (on `main` since 2026-12-16)

Everything on `main` since v0.1.0, plus `feat/presenter-screens` and
`fix/zotero-host`, checked on a Windows 11 PC (i5-8350U, one 1366x768
screen). Next release: Zotero add-on and marketplace on, all presenter
features. The release is the user's own step: never tag or publish.

- Fixed: PDF tests looked in `vendor/pdfium/lib` (CI on Windows was red),
  add-on icons did not draw (asset loader took only `/` paths), a Typst deck
  after a LaTeX project kept the old SyncTeX (no slide pictures, no
  following; on the Mac too), the Slidev test needed developer mode.
- Checked live through `automation` on a test instance (`EDITOR_HOME` in a
  scratch folder): fresh setup, Beamer/Typst/Slidev slide view and
  following (needs Auto-scroll on, off by default on both systems), outline
  pictures, new slide and Ctrl+Z, document type `[modes]`, aspect ratio,
  README beside Slidev, catalog install with consent, update and uninstall
  while the add-on runs, the `\cite` picker. Slidev export uses Chrome or
  Edge through `--executable-path`.
- Zotero add-on: real-library tests against Zotero 10 with the local API;
  data folder `%USERPROFILE%\Zotero` from `prefs.js`; `zotero://` is
  registered by Zotero. 10k items: read 105 ms, duplicates 44 ms (Mac 70 ms,
  slower CPU). Catalog still lists 0.3.0; 0.3.1 is not published.
- Idle CPU: about 0.5 % of one core, the same in v0.1.0. gpui's
  `VSyncProvider` invalidates every window 60 times a second; the Mac's
  display link ticks too while a window shows, but stops when it is covered.
  Fixing it needs a gpui patch upstream.
- Left for a person: two screens (presenter, screen choice, countdown),
  full screen talk keys, Handout and Script downloads (save dialog), MiKTeX
  beside TeX Live, Zotero with real items (From Zotero link, full text,
  Show in Zotero, Open PDF).

## Windows VM check (branch `fix/windows-paste`, 2026-12-23)

Windows 11 ARM64 in UTM on the M2 Mac, the x64 build under emulation,
driven through `automation` (tools in `~/VMs/win11/tools`). Not for numbers:
emulation and software rendering are slower than a real PC.

- Fixed: paste or Enter after a line ending in a multibyte character
  panicked (`line_ending`, v0.1.0 crash); the PDF column left the editor no
  room on small screens; the presenter header hid End presentation at 1024
  px; two users or test homes shared one single-instance pipe; uninstalling a
  running add-on failed on the file lock; epstopdf's shell escape note was a
  warning; cite keys for Greek, Cyrillic, Serbian and Turkish names, HTML in
  titles, `anon` only for a bare year; full-text hits in the picker came
  without details; a commit with no git name failed with git's own text (now
  the computer's user name, git settings untouched); Zotero add-on details
  while Zotero runs (local API fallback, editor-zotero `fix/bulletproof`).
- Checked: catalog install, picker in many scripts, From Zotero, full text,
  Open PDF, Show in Zotero, uninstall while running; slides, talk keys on a
  German keyboard, countdown, laser, Esc, handout save dialog, sleep held
  during a talk; fresh setup (Typst, TeX Live); Typst deck with CJK; vim with
  AltGr; Markdown preview with tables and math; SyncTeX from the PDF in a
  folder with an umlaut and a space; git init, stage, commit; live session
  with the Mac guest (edits, suggestion, comment); MiKTeX first on the
  `PATH` still builds with TeX Live.
- Installer (Inno Setup, built in the VM as 0.1.99 over v0.1.0): update
  keeps settings and projects, Explorer double-click opens the project
  (Windows asks once when MiKTeX also claims `.tex`), uninstall removes
  registry, PATH and files. Fixed: uninstalling while Editor ran left
  `editor.exe` behind and the app running; the uninstaller now asks to close
  it (silent: aborts cleanly). Editor quits on WM_CLOSE, so setup's Restart
  Manager can close it on a real PC; in the ARM VM `XtaCache` holds the exe.
- Robustness tests (`tests/robustness.rs` in build, citations, editor_core):
  every parser on text cut anywhere and with any script or control
  character put anywhere, and random editing with vim, undo, remote edits
  and reloads. Found and fixed: `\verb` at a line end crashed the citation
  scan (a background panic ends the app; in v0.1.0 too); a lone `\r` made
  offsets lie past the line (paste now turns it into a line break); a vim
  visual selection crashed after an edit from elsewhere shortened the text.
  A file changed on disk (git pull, a linked `.bib` in sync, an agent) left
  the cursor at its old byte offset, and a redo after it threw it to the
  top; cursors now move with the text.
- Speed (Mac M2, release, 8000 lines, 400 headings, 5000 sources): a key
  took 11.8 ms, 9 ms of it the outline, laid out and painted whole in every
  frame; now only rows near the view are built (2.8 ms). The `\cite` picker:
  12.8 ms per key, mostly `str::find` setting up a searcher per field, and
  all 200 rows laid out; now 3.9 to 5 ms. Idle: 0.8 % of a core, 175 MB.
- Left for a real PC: two screens.

## What's new after an update (2026-12-07)

The tour (`tour.rs`) doubles as the news: each step has a stable `id`, and
`settings.tour_seen` keeps the ids a user has seen. After an update a bar
under the top bar says "Editor has N new things" (No, thanks / Show me);
Show me runs only the unseen steps, Help > What's new runs them any time.
A new feature that people should notice gets its own step with a new id;
`FIRST_RELEASE` stays as v0.1.0 shipped it. Steps with `needs_addons` show
only in builds with add-ons.

## Slides (on `main` since 2026-12-04)

Slides are core, plan in [plans/slides.md](plans/slides.md).

- Done: every item of the plan, phases 1 to 3.
  - Writing: frame-only build, overflow check, `[fragile]` lint and fix,
    shared TeX folders, outline, slide view, Beamer completions and package
    hints, templates (LaTeX, Typst, Markdown), precompiled preamble for decks.
  - Presenting (`presenter.rs`): audience and presenter windows on two
    screens (`Talk`, `TalkWindow`, `workspace.rs` `open_talk`/`end_talk`),
    notes from `\note`, `#note`, Slidev comments or note pages
    (`build::notes`), talk keys, overview grid, laser, black/white, resume
    (`talks.json` in the data dir).
  - Handout: `BuildRequest.handout` builds `.build/<main>-handout.tex`, which
    passes `handout` to Beamer and inputs the deck.
  - Markdown: Slidev (`build::slidev`, `Engine::Slidev`): its own export
    with `--with-clicks`, the PDF's bookmarks map pages to slides instead of
    SyncTeX, "Install Slidev" runs npm in the deck's folder. Pandoc slides
    are gone. Real export test: `SLIDEV_MODULES=<dir>/node_modules cargo
    test -p build slidev_deck -- --ignored`.
  - Deck detection (`build::is_deck`, no setting): first `\documentclass`
    is exactly `beamer` (options over lines); Typst `presentation-*` page or
    an `@preview/` slide package import; Slidev by a Slidev-only headmatter
    key or theme, or `package.json` with `@slidev/cli` plus `slides.md`,
    a file the scripts name, frontmatter or a `---` split. README and the
    like never. The `package.json` answer is cached 2 s (checked per frame).
- Untested by hand: two screens.
- Phase 4 (`feat/slides-2`, merged 2026-12-04): Document type override (`[modes]` in `.editor.toml`,
  `build::deck_mode`), wider detection, F5/Shift+F5, Script (PDF) and
  lecture templates, slide pictures in the outline, new/duplicate/move
  slide and aspect ratio (`build::slides`). Every slide command shows only
  for a deck (`Workspace::slide_dialect`, palette group "Slides"): a paper
  sees none of it. Live tests in the worktree `Editor-slidetest`.

## Agent bridge (on `main` since 2026-12-16)

AI tools such as Claude Code can work on the open project through the MCP
server `tools/editor-mcp`. Opt-in: setting `agent_bridge`, off by default,
Settings row "Let AI tools work on this project"; off means no port and no
token file. Editor side: `crates/app/src/automation.rs`, `agent.rs`,
`agent_context.rs`, `agent_pdf.rs`, `agent_nav.rs` (cargo feature `agent`, in the default
features). Tools: map, read by address, cite search, find, context pack,
verify, patch (one undo step, unsaved, or suggest), build, pdf, navigate,
project actions. Tour step `ai-tools`. User guide:
`tools/editor-mcp/README.md`; plan: [plans/agent-mcp.md](plans/agent-mcp.md).

## Add-ons and Zotero (on `main` since 2026-12-04)

The add-on work of `exp/addons` reached `main` on 2026-12-04, with the
user's yes. The Zotero add-on lives in its own repo
[sudo-Oliver/editor-zotero](https://github.com/sudo-Oliver/editor-zotero):
sync, a linked `.bib`, search in the `\cite` menu, offline and fast.

- The user's citation format is never rewritten: no change to the style,
  preamble or cite commands, and the user's `.bib` only gets entries
  appended (`citations::addition`). Keys never change once given.
- Host API so far (feature `bib_write`): `AddBibEntry`, `WriteManagedBib`
  (a file whose first line is `% editor:managed` gets no new entries; it stays
  editable, its bookkeeping lines are drawn dimmed), and
  `CitationEntry.bibtex`: a picked source goes into the bibliography before
  its key is cited.
- Native look (2026-12-01): `CitationEntry.item_type` gives each picker row
  an item-type icon (`bib::item_icon`, icons `item-*`), rows the project
  lacks carry the add-on's icon; `InfoSection.marks` brings annotations with
  their Zotero color (`theme::mark_color` inks them in paper mode);
  `InfoAction.icon`; `OpenUrl` (manifest `url_schemes`) for "Show in Zotero";
  `SetFileBanner`/`BannerAction` put a line above a linked `.bib`. Picker
  details and hover card share `citation_card::source_info`. Zotero's words:
  My Library, group names, Notes, Annotations.
- Picker: `CitationQuery`/`CitationHits` bring full-text hits from the add-on
  (with the place in the PDF); rows rank: own `.bib`, literal matches, PDF
  hits, loose matches.
- Agents drive the editor through `tools/editor-mcp` (an MCP server, outside
  the workspace) and the cargo feature `automation` (`crates/app/src/
  automation.rs`, never in a release): type, keys, actions, click, state,
  screenshots. Build with `cargo build -p app --features addons,automation`.
- Each work once: the add-on merges Zotero's own duplicates (DOI, ISBN, or
  title + year + authors; two DOIs never merge), and `CitationEntry` carries
  doi/title/year/authors so that `bib::CitationRows` shows a work the project
  has as the project's entry and a new one under the key it will get
  (`keygen`, then `AddBibEntry` with that key; a key of another work is never
  reused).
- Zotero need not run: with it closed the add-on reads `zotero.sqlite` and the
  FTS5 index in `fulltext.sqlite` read-only and lock-free; with it running and
  its API on, the local API. Measured at 10k items: read 70 ms, picker rows
  45 ms (then kept until something changes), a keystroke under 5 ms, full text
  under 2 ms.
- Linked bibliographies: File or file tree > New file > From
  Zotero links a `.bib` to the library, a group or a collection (with the
  ones inside), declares it as the document does (`citations::declare`), and
  keeps it in step every 3 s while linked, about 2.5 s from saving in Zotero
  to the file. The file stays editable: `citations::managed` marks each entry
  (`% source: <id> <hash>`) and never overwrites one the user changed; what
  the user deletes stays out (`.editor/managed/<file>.json`), cited entries
  stay when Zotero drops them. Links live in `.editor/zotero.json`.
- Notes, highlights and "Open PDF" for a source in the picker's details and
  the hover card (`CitationFocus`/`CitationInfo`/`CitationAction`); the PDF
  opens read-only in a tab beside the build's PDF (`OpenPdf`).
- A project moves between computers through git: `.editor` (hidden in the
  file tree) holds links and ledgers by Zotero's own keys, no paths. What a
  computer's Zotero has held lives outside the project (data dir
  `managed/<hash>.json`), so a clone whose Zotero has not synced yet drops
  nothing and its banner says "not in Zotero on this computer yet". Saving
  one's own `.bib` syncs the links again, so a key moves between files
  without ever being in two.
- No account, nothing leaves the computer: no web API, no zotero.org.

## Rules for the project

- **Lightweight, no bloat.** Keep the features that were asked for, drop the
  extras nobody asked for. Lazy work, no new crates, no repaint without a
  change, zero CPU when idle. Measure before and after.
  - Exception: live collaboration is in the core (`crates/collab`, yrs and
    iroh), behind a cargo feature, and starts nothing until a session opens.
- **No emojis** in any text inside the app, also when a pasted spec has them.
  Use the drawn icons in `crates/app/assets/icons` or plain text.
- **Add-ons in their own repos.** The AI add-on lives in
  [sudo-Oliver/editor-ai](https://github.com/sudo-Oliver/editor-ai). The editor
  repo keeps only the add-on host, the protocol (`crates/addon_api`) and the
  marketplace. No AI code, backends or AI shortcuts in this repo.
- **Citations: pure language support in the core, services in add-ons.** The
  core covers every LaTeX and Typst citation and reference feature (all cite
  commands, .bib and Hayagriva, labels, multi-file projects), fast and
  correct, since citation errors are fatal in books and theses. Zotero,
  DOI/arXiv lookup and clipboard import go to add-ons.
- **Problem reports go to GitHub issues** of sudo-Oliver/Editor, never email.
  A GitHub account is the one requirement; everything technical is prefilled,
  the user only describes the problem in their own words.
- **Setup for a fresh machine.** Someone who downloads from GitHub Releases,
  with no terminal knowledge, must end with a working LaTeX and/or Typst
  after the setup, first time, and fast (an hour is unacceptable). Users wait
  in the setup until a test compile passed, with clear progress. Always a
  manual path too, which says exactly where each file goes. Show size and
  purpose of big installs (MacTeX, MiKTeX) first. Git is not a setup step,
  but connecting it from the git panel must be one click.
- **Release:** macOS and Windows x86_64 ship together. Windows must look, work
  and perform like the Mac app. Both unsigned (no money for certificates);
  free options such as the SignPath Foundation are fine. Clear first-open
  guides for Gatekeeper and SmartScreen.

## AI add-on

- For people who use the Claude app or claude.ai, not Claude Code. Its UI
  never says "Claude Code", "CLI" or "Terminal"; onboarding is one "Sign in
  with Claude" button, and the add-on installs and logs in the engine itself.
- Works without an Anthropic API key (Claude subscription, also Gemini).
- Feels like claude.ai in the editor: drop or paste images, PDFs and CSVs
  into the chat; plots, figures, tables and BibTeX come back as cards with a
  preview and Insert at cursor / Save to project / drag into the document.
- Strictly opt-in: without the enabled add-on the editor shows nothing AI.
  Settings > Add-ons turns it on and off, all at once.
- State: editor-ai v0.4.0 on `main` speaks add-on API 1 (Claude through the
  installed `claude` with stream-json, OpenAI-compatible APIs, local models,
  MCP tools, one approval gate, usage limits, model and effort dropdowns).
  Its branch `feat/protocol-v2` moves the panel to add-on API 2 and is not
  merged yet. The editor side of API 2 is merged.
- Plan: [plans/claude-addon-protocol-v2.md](plans/claude-addon-protocol-v2.md).

## Live collaboration and review

Built and in the repo:

- `crates/collab`:
  - `Project` is the yrs CRDT, owned by the UI thread in step with the editor.
  - `Session` is transport only, with a replica for syncing newcomers and
    checking roles (Editor, Reviewer, Reader). Reader updates are dropped,
    their comments go through `Intent`. Reviewer updates must pass
    `apply_suggestions_only`, or the reviewer is banned.
  - `track()` turns edits into suggestion ops plus restores, so deletions
    stay struck through. `ReviewFile` is the `.review` format.
- App: `crates/app/src/collab_session.rs`. Review state is saved in the
  project at `.editor/review.ydoc` and `.editor/review.json`, 2 s after a
  change.
- Headless guest for tests: `cargo run -p collab --example guest -- <code>`.

Open on purpose:

- Reviewer enforcement detects violations but cannot undo them; a CRDT
  cannot roll back.
- Guests cannot rejoin after the host quits.
- Files changed outside the editor while it was closed are not synced live.
- The relay URL is not configurable.

Goal behind it: local-first writing together, also for thesis
reviews with supervisors.

## Windows pitfalls

- `cargo-xwin` only for quick compile loops; final linking and tests on the
  `windows-latest` runner.
- Strip `\\?\` from `canonicalize` results, above all before paths go to
  pdflatex, latexmk, biber, typst, tectonic or pandoc; TeX aborts on them.
- Caption buttons must be exact `WindowControlArea::{Min, Max, Close}` plus a
  `Drag` area, or Snap Layouts and double-click maximize break.
- Single instance through a named pipe: the second instance calls
  `AllowSetForegroundWindow(pid of the first)` before it exits, or the window
  stays behind Explorer.
- The manual checklist is [../windows-test.md](../windows-test.md).

## Branches (2026-12-16)

Everything is on `main`. Left aside on purpose:

- Tag `archive/perf-no-waiting`: what `perf/no-waiting` had beyond
  `perf/reliability` (background save, stripped release, view caching), left
  out on purpose.
- Tag `archive/release-without-apple`: publishing from the Mac without a
  Developer ID, superseded by the release workflow.

## Developing on Windows

1. Install [rustup](https://rustup.rs) (the repo pins Rust 1.98.1 in
   `rust-toolchain.toml`), the Visual Studio Build Tools with "Desktop
   development with C++", and Git for Windows.
2. In Git Bash: `scripts/fetch-pdfium.sh` (puts `pdfium.dll` into
   `vendor/pdfium/bin`).
3. `cargo run --release -p app -- examples/overleaf-sample`

## Releasing

Push a tag `vX.Y.Z` (the version in `Cargo.toml` must match and be higher than
the last release). `.github/workflows/release.yml` builds the universal dmg
and the Windows installer and attaches both to a draft release. Test the
draft's downloads, then publish it; installed apps see only published
releases.

## Plans

| Plan | Topic |
|------|-------|
| [release.md](plans/release.md) | Audit, Windows port, first release |
| [claude-addon-protocol-v2.md](plans/claude-addon-protocol-v2.md) | Add-on protocol v2, editor-ai, MCP |
| [addon-system.md](plans/addon-system.md) | Add-on system and AI agent |
| [citations.md](plans/citations.md) | Citations and references in the core |
| [git-integration.md](plans/git-integration.md) | Native git integration |
| [pdf-panel.md](plans/pdf-panel.md) | PDF panel: selection, links, auto-follow |
| [performance-audit.md](plans/performance-audit.md) | Performance and bloat audit |
| [latex-package-suggestions.md](plans/latex-package-suggestions.md) | Suggestions for any LaTeX package |
| [slides.md](plans/slides.md) | Slides: Beamer, Typst and Markdown decks |
| [agent-mcp.md](plans/agent-mcp.md) | Agent bridge and editor MCP |
| [fix-keystroke-panic.md](plans/fix-keystroke-panic.md) | Fix for the `secondary-a` keystroke panic |
