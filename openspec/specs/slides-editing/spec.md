# slides-editing Specification

## Purpose
Edit a deck slide by slide, start from a template, and change its aspect ratio, in every dialect the editor knows.

## Requirements

### Requirement: Slide commands edit in one undoable step
The system SHALL offer, for a deck's source file, New slide, Duplicate slide, Move slide up, Move slide down and aspect ratio (16:9, 16:10, 4:3). Each command SHALL replace text in one place so one undo takes it back. The dialect SHALL follow the deck: Beamer frames, Touying `==` headings, Typst `#slide(...)` calls, plain Typst pages separated by `#pagebreak()`, or Slidev slides between `---` lines.

#### Scenario: New Beamer slide
- **WHEN** the cursor is inside a frame and New slide runs
- **THEN** an empty `\begin{frame}{...}` is inserted after the current frame, with the cursor in the title

#### Scenario: Duplicate
- **WHEN** Duplicate slide runs
- **THEN** a copy of the whole slide follows the original and the cursor sits at the same place in the copy

#### Scenario: Aspect ratio of a Beamer deck
- **WHEN** the aspect ratio is set to 16:10
- **THEN** the `aspectratio=1610` class option is changed in the one place that sets it

### Requirement: Moving refuses what it cannot do safely
The system SHALL refuse, with a status message and no change to the file: moving the first slide up ("This is the first slide."), the last slide down ("This is the last slide."), a Slidev first slide (it holds the deck's settings and stays first), two frames that share a line, and any slide command with the cursor on no slide.

#### Scenario: Two frames on one line
- **WHEN** `\end{frame}\begin{frame}` share a line and the user moves a frame
- **THEN** the file is unchanged and the status says to put each on lines of its own

#### Scenario: Last slide moved down
- **WHEN** the cursor is on the last slide and Move down runs
- **THEN** the status says "This is the last slide." and nothing changes

### Requirement: Slide titles style follows the deck
The system SHALL, for a Typst `#slide` deck, insert `#slide(title: [...])[...]` when the deck's first slide uses `title:` (or has no slide and does not use Polylux), and `#slide[ = ... ]` with a heading otherwise.

#### Scenario: Deck using title argument
- **WHEN** the first existing slide is `#slide(title: [Intro])[...]`
- **THEN** New slide inserts a slide with a `title:` argument

### Requirement: Slide templates compile first time
The system SHALL offer, under New project, the templates "LaTeX slides" (Beamer 16:9 with steps, columns and notes), "Typst slides" (plain Typst, no package needed), "Lecture (LaTeX)" and "Lecture (Typst)" (slides and an A4 script from one source, one file per lecture), and "Markdown slides" (a Slidev deck with its `package.json` and a `.gitignore` for `node_modules/`). The Typst templates SHALL import no package from Typst Universe.

#### Scenario: Offline first compile
- **WHEN** a new project is made from "Typst slides" on a machine without network
- **THEN** it compiles to a deck PDF

#### Scenario: Markdown slides need Node
- **WHEN** a project from "Markdown slides" is built for the first time
- **THEN** the editor offers to install Slidev instead of failing silently
