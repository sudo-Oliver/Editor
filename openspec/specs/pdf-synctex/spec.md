# pdf-synctex Specification

## Purpose
Connect source and PDF both ways: from a source line to its place in the PDF, from a click in the PDF to its source line, and optionally keep the PDF following the cursor.

## Requirements

### Requirement: Forward search finds a line's place
The system SHALL map a one-based source line of any file the build read (including included files and, for a frame preview, the main file in place of its frame copy) to a page and a rectangle in PDF points with origin at the top left. A line with no output of its own (a blank line, a comment) SHALL use the next line of the same file that has output, and a line past the end SHALL use the file's last line with output. Records of one row SHALL be joined into one rectangle, and a line with no box height SHALL get a default height. A file the build did not read SHALL give no location.

#### Scenario: Blank line
- **WHEN** the cursor is on a blank line between two paragraphs
- **THEN** the PDF position is that of the next line that produced output

#### Scenario: Included file
- **WHEN** the cursor is on line 1 of `sub/part.tex`
- **THEN** the page and row of that line in the PDF are found

#### Scenario: Unknown file
- **WHEN** the file was not part of the build
- **THEN** no position is found and the status says "This line has no position in the PDF."

### Requirement: Backward search finds the line under a click
The system SHALL, on Cmd/Ctrl+click on a page, find the tightest box under the point, take the output record nearest to the click inside that row, and open its file at its line. With no box under the point it SHALL use the nearest record on the page. Presenting SHALL NOT do backward search. The click SHALL NOT make an automatic follow scroll the PDF away.

#### Scenario: Click in an included file's text
- **WHEN** the user Cmd+clicks text that came from `sub/part.tex`
- **THEN** that file opens with the cursor on the source line of the text

#### Scenario: Click in empty margin
- **WHEN** the click is on a page with no box under it
- **THEN** the nearest line on that page is used

### Requirement: Lookups stay fast on long documents
The system SHALL answer a forward lookup by bisection on an index built once when the SyncTeX file is read in the background, so lookups on a document with millions of records take well under one millisecond and never block typing.

#### Scenario: Large book
- **WHEN** the SyncTeX file has two million records
- **THEN** a forward lookup is a bisection, not a scan of all records

### Requirement: Slides of a frame are listed once
The system SHALL list, for a range of lines in a file, the pages they reach in order and once each, and for a page, the source lines that put something on it, each once in record order. These lists SHALL serve the slide overflow marks, the slide view's last overlay page and the speaker notes.

#### Scenario: Frame over two pages
- **WHEN** lines 1 to 20 of `main.tex` reach pages 0 and 1
- **THEN** the page list is `[0, 1]`

### Requirement: Navigation says why it is unavailable
The system SHALL explain, instead of failing silently, why source and PDF navigation is off: "PDF navigation works for LaTeX only. <engine> produces no SyncTeX data." for engines that write none (Typst, Pandoc), "PDF navigation needs a finished LaTeX build." before the first build, and "PDF navigation needs a finished Slidev build." for Slidev before its export. Typst decks SHALL still follow slides by counting: the n-th slide heading is the n-th page when the counts match.

#### Scenario: Typst document
- **WHEN** the user asks for the PDF position of a line in a Typst paper
- **THEN** the status says that PDF navigation works for LaTeX only

### Requirement: Auto-follow is optional, calm and loop-free
The system SHALL, when "auto scroll PDF" is on (default off), move the PDF to the cursor's line 150 ms after the cursor settles on a new line, without flashing and without an entry in the link history. It SHALL scroll only when the target is outside the middle half of the view, then center it. Moving the cursor because of a backward search SHALL NOT trigger a follow. Turning it on SHALL follow at once or say why it cannot. The setting SHALL persist across restarts. It SHALL do nothing but a boolean check while off.

#### Scenario: Target already in view
- **WHEN** the cursor moves to a line whose PDF position is between 25 % and 75 % of the view height
- **THEN** the PDF does not scroll

#### Scenario: Cmd+click then no jump back
- **WHEN** auto-follow is on and the user Cmd+clicks a PDF line
- **THEN** the editor jumps to the line and the PDF stays where the user clicked
