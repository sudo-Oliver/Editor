# core-suggestions Specification

## Purpose
Completion popup, snippets with slots and the toolbar's insertions. All of it works offline from fixed lists and the parse trees of the open files.

## Requirements

### Requirement: Popup only where it helps
The system SHALL show suggestions only at command, environment, reference and Typst code positions, never in plain prose.

#### Scenario: Prose
- **WHEN** the user types ordinary words, text after `%`, an escaped `\%` followed by words, or `\fr` in a Markdown or plain file
- **THEN** no popup appears

#### Scenario: Commands
- **WHEN** the user types a backslash command prefix in LaTeX
- **THEN** matching commands and environments appear, at most a short fixed number, without duplicates

#### Scenario: Finished word
- **WHEN** the typed text already equals the only suggestion
- **THEN** the popup closes

#### Scenario: Setting off
- **WHEN** automatic suggestions are turned off in the settings
- **THEN** the popup does not open by itself

### Requirement: Suggestions follow the project
The system SHALL add the project's own labels, commands and package commands and leave out commands of packages that are not loaded.

#### Scenario: Missing package
- **WHEN** a command belongs to a package the document does not load
- **THEN** it is not suggested

#### Scenario: Labels
- **WHEN** the user types a reference command
- **THEN** every reference command suggests labels, labels show what they are, and `\eqref` prefers equation labels

#### Scenario: Beamer
- **WHEN** the document is not a Beamer deck
- **THEN** frame commands, deck-only environments and overlay specifications are not offered, and in a deck they are

### Requirement: Citation commands open the picker
The system SHALL open the citation picker after every LaTeX cite command and after a bare `@` in Typst.

#### Scenario: Cite variants
- **WHEN** the user types a prefix such as `\citep`, `\textc` or `\parenc`
- **THEN** the matching variants are offered, with plain `\cite` first among its own variants, and accepting one opens the picker

#### Scenario: Picker in place
- **WHEN** the user types `\cite{`
- **THEN** the command popup does not compete with the citation picker

### Requirement: Snippets with slots
The system SHALL insert templates whose slots are visited with Tab.

#### Scenario: Walk the slots
- **WHEN** a snippet such as a fraction is inserted
- **THEN** the first slot is active, Tab moves to the next, and after the last Tab the cursor ends after the snippet

#### Scenario: Default text
- **WHEN** a slot has default text
- **THEN** it is selected and typing replaces it

#### Scenario: Selection
- **WHEN** text is selected when a snippet is inserted
- **THEN** it fills the first slot

#### Scenario: Undo
- **WHEN** the user undoes a snippet
- **THEN** the whole snippet is removed and slot mode ends

#### Scenario: Several cursors
- **WHEN** several cursors are active
- **THEN** the snippet text is inserted without slots

#### Scenario: Math
- **WHEN** a math snippet is inserted outside a formula
- **THEN** it gets dollar signs, and inside a formula it does not

### Requirement: Toolbar insertions
The system SHALL insert language-specific templates from the toolbar.

#### Scenario: Citations and figures
- **WHEN** the user inserts a citation or figure
- **THEN** the command and file name follow the document's language, and special characters in a figure path are escaped

#### Scenario: Tables and code
- **WHEN** the user inserts a table or code block
- **THEN** the table has one slot per cell and a code block takes the selection

#### Scenario: Symbols
- **WHEN** a symbol from the symbol list is inserted
- **THEN** every symbol compiles
