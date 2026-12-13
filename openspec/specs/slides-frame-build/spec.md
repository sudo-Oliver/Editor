# slides-frame-build Specification

## Purpose
Keep the write-and-look loop of a Beamer deck short and honest: build only the frame being edited, warn about slides Beamer cut off, and refuse verbatim code in a frame that is not fragile.

## Requirements

### Requirement: A fragile frame is checked before compiling
The system SHALL, before compiling a LaTeX Beamer deck, report an error "This frame shows verbatim code and needs [fragile]" on the first line of each frame that contains `lstlisting`, `minted`, `verbatim`, `verbatim*`, `Verbatim`, `semiverbatim` or `\verb` without `[fragile]` (or `fragile=...`, or `containsverbatim`) among its options. When such an error exists the system SHALL NOT start TeX and SHALL keep the last good PDF on screen. Code in comments and commands such as `\verbatiminput` SHALL NOT count.

#### Scenario: Verbatim code in a plain frame
- **WHEN** `\begin{frame}{Code}` contains `\begin{lstlisting}` and a build starts
- **THEN** the build fails at once with the fragile error at the frame's line, and no TeX run happens

#### Scenario: Already fragile
- **WHEN** the frame is `\begin{frame}[fragile]{Code}`
- **THEN** no fragile error is reported

#### Scenario: Not a Beamer file
- **WHEN** the main file is not Beamer, or the engine is Typst
- **THEN** the check does not run

### Requirement: The fragile fix is applied only when chosen
The system SHALL offer a fix that adds `fragile` to the frame's options and SHALL change the file only when the user chooses it. The fix SHALL put `fragile,` in front of existing options, replace empty `[]` with `[fragile]`, or insert `[fragile]` after any overlay specification such as `<2->`.

#### Scenario: Frame with options
- **WHEN** the user applies the fix to `\begin{frame}[t]{Code}`
- **THEN** the line becomes `\begin{frame}[fragile,t]{Code}`

#### Scenario: Frame already fragile
- **WHEN** the frame already has `fragile` among its options
- **THEN** no edit is offered

### Requirement: Overfull slides become one warning per frame
The system SHALL turn the `Overfull \vbox (...pt too high)` warnings of a Beamer deck's build into one warning per frame, placed on the frame's first line, worded "The slide runs N pt past the bottom" with N rounded up from the largest overflow of any overlay of that frame. The PDF panel SHALL mark the pages of such frames, all their overlay steps, with a red edge outside presenting. Presenting SHALL never show the marks.

#### Scenario: Two overlays overflow
- **WHEN** two overlay pages of one frame report overfull boxes of 3.2 pt and 9.4 pt
- **THEN** one warning "The slide runs 10 pt past the bottom" is shown on the frame's first line

#### Scenario: Not a Beamer deck
- **WHEN** the main file is not Beamer
- **THEN** overfull box warnings stay as TeX reports them

### Requirement: Only the frame being edited is built while typing
The system SHALL, for a Beamer deck built with pdfLaTeX or LuaLaTeX, build only the frame that holds the cursor when a build is started by typing in the main file, provided a full build has left an `.aux` file and the build is not a clean build. The copy of the main file SHALL keep every line number of the original, so errors and SyncTeX lead to the main file. The frame build SHALL run once, reuse the deck's last `.aux`, `.toc`, `.nav`, `.snm`, `.out` and `.bbl`, and use the deck's precompiled preamble when that has proved good. Frame previews SHALL NOT modify the user's source.

#### Scenario: Edit a frame in a long deck
- **WHEN** the user types inside a frame and the build is due
- **THEN** the PDF shows only that frame's pages (all overlay steps), and the build time does not depend on the length of the deck

#### Scenario: Frame build cannot be used
- **WHEN** the frame cannot be marked safely, the frame build fails, or it writes no new PDF
- **THEN** the whole deck is built instead, with the errors where they belong

#### Scenario: Cursor leaves the frame
- **WHEN** the cursor moves to another frame or another file
- **THEN** the whole deck is built again, except when the frame only grew and the cursor is still in it

#### Scenario: Presenting
- **WHEN** the user presents while a frame preview is on screen
- **THEN** the whole deck is built first, and the talk starts after it succeeds

### Requirement: Extra TeX folders are on the search path
The system SHALL add the project's configured extra TeX folders (those that exist, as plain full paths) to `TEXINPUTS`, `BIBINPUTS` and `BSTINPUTS` for every build, so decks can share theme files.

#### Scenario: Shared theme folder
- **WHEN** the project's configuration lists `../lecture-theme` and the folder exists
- **THEN** `\usetheme{uni}` finds `beamertheme-uni.sty` there
