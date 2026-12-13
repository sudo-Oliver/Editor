# citations-picker-hover Specification

## Purpose
Citing and following citations in the editor: the citation picker that opens while typing, how a chosen key is written into LaTeX, Typst and Markdown, the hover card, and jumping to a definition.

## Requirements

### Requirement: The picker opens from the index
The system SHALL open the citation picker when `\cite{` (any cite command), `@` in Typst, or `[@` in Markdown is typed in an open project and something can be picked (before the first index is built it opens anyway), using the index only, without scanning the project. Taking the typed key back with Backspace SHALL NOT reopen it at that place.

#### Scenario: Typing a cite
- **WHEN** the user types `\cite{` in a project with entries
- **THEN** the picker lists entries without a delay of scanning files

#### Scenario: Index not built yet
- **WHEN** the index has not finished its first build
- **THEN** the picker still opens

### Requirement: Picker search and rows
The system SHALL show each entry with its item-type icon, authors, year, title and venue, list the entries (and, in Typst and Markdown, the labels) of the project, hide keys already in the same cite, and show at most 200 rows. Rows SHALL rank in this order: matches of the project's entries by the index search, then add-on sources that hold the query as whole words, then sources an add-on found in the text of their PDF (with the passage), then loose matches.

#### Scenario: Already cited key
- **WHEN** the cite already holds `smith2020` and the picker is open again for the same cite
- **THEN** `smith2020` is not in the list

#### Scenario: Typst labels
- **WHEN** the picker opens after `@` in Typst
- **THEN** both bibliography entries and labels of the document are offered

### Requirement: Accepting a key writes only the key
The system SHALL insert only the key at the cursor and add a closing `}` (LaTeX), `>` (Typst `#cite(<`) or `]` (Markdown) only when it is missing, and in a LaTeX comma list SHALL add the `, ` separator when another key follows. Outside a cite command it SHALL insert a full citation for the language, and for other file types put the key on the clipboard and say so.

#### Scenario: Key inside open braces
- **WHEN** the user picks `smith2020` after `\cite{` with no closing brace
- **THEN** `smith2020}` is written and the cursor moves past it

#### Scenario: Another key in a list
- **WHEN** the cursor is before an existing key inside the braces
- **THEN** the key is written followed by a comma and space

#### Scenario: Plain text file
- **WHEN** the active file is not LaTeX, Typst or Markdown
- **THEN** the key is copied and the status line says it is on the clipboard

### Requirement: Citing several keys
The system SHALL keep the picker open after Cmd+Enter (Ctrl+Enter on Windows) cites a key, with a comma (LaTeX), `#cite(<` or `@` (Typst), or `; @` (Markdown) ready for the next one, and hide the keys already chosen.

#### Scenario: Two sources
- **WHEN** the user presses the cite-another shortcut on one row and Enter on another
- **THEN** both keys are in the same citation

### Requirement: Sources from add-ons enter the bibliography first
The system SHALL, when a row is a source an add-on offers that the project lacks, add it to the project's bibliography (see citations-adding-entries) before the key is written, so the citation never points nowhere. The row SHALL show the key the work will get; a work the project already has SHALL show once, as the project's entry. If adding fails, nothing is cited and the message is shown.

#### Scenario: Offered work already in the project
- **WHEN** an add-on offers a source with the DOI of an entry the project has
- **THEN** one row is shown, with the project's key

#### Scenario: Add fails
- **WHEN** the project has no bibliography file the entry can go to
- **THEN** no key is written and the status line gives the reason

#### Scenario: Same work already cited here
- **WHEN** the work resolves to a key that the cite already holds
- **THEN** nothing is inserted and the status says it is cited here already

### Requirement: Details beside the list
The system SHALL show the full entry for the chosen row (authors, title, venue, year, DOI) in the paper-mode-aware palette, and, when an add-on provides them, its notes, marked passages with their color, and actions such as opening the PDF. Passages SHALL be limited to 12 in the picker and 4 in the hover card.

#### Scenario: Long annotation list
- **WHEN** an add-on gives 20 marked passages
- **THEN** 12 show in the picker details with "and N more"

### Requirement: Hover card
The system SHALL show, when the pointer rests on a cite key, the entry, and when an add-on gives more for the key, its notes and actions in a compact card. Hovering a label SHALL show its environment, number and caption start.

#### Scenario: Hover a key
- **WHEN** the pointer rests on `vaswani2017` in `\citep{smith2020, vaswani2017}`
- **THEN** the card is for vaswani2017, not for smith2020

### Requirement: Jump to the definition
The system SHALL open the `.bib`, `.yml`, `.tex` or `.typ` file at the entry or label under a Cmd+click (Ctrl+click on Windows) or a Go to Definition command, selecting its name. In Typst, a label SHALL win over an entry of the same name. A name with no definition, or whitespace and other text, SHALL do nothing.

#### Scenario: Cite key
- **WHEN** the user Cmd+clicks `vaswani2017`
- **THEN** its `.bib` file opens with the key selected

#### Scenario: Typst name that is both
- **WHEN** `@intro` is both a label and a bibliography key
- **THEN** the jump goes to the label

#### Scenario: Plain text
- **WHEN** the click is on text that is not a key or label
- **THEN** nothing opens, and ordinary Cmd+click behavior such as multiple cursors stays

### Requirement: Reference suggestions
The system SHALL offer the labels of the whole project when typing a reference command, each with its kind, number and caption start (`figure 3.2: Results of the run`, caption cut at 48 characters).

#### Scenario: Label detail
- **WHEN** a figure label has number 3.2 and a caption
- **THEN** its suggestion detail reads `figure 3.2: ` followed by the caption
