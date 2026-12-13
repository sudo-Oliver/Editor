# core-text-editing Specification

## Purpose
The editing engine: buffer, selections, undo and redo, auto-pairing and line endings, which must never corrupt text or crash on unusual input.

## Requirements

### Requirement: Undo and redo
The system SHALL undo and redo edits in groups, restoring text and selections.

#### Scenario: Typing groups
- **WHEN** the user types several characters in a row
- **THEN** one undo removes them all and one redo brings them back

#### Scenario: Dirty flag follows history
- **WHEN** the user types after a save and then undoes back to the saved revision
- **THEN** the document is no longer marked unsaved

#### Scenario: Reload keeps history
- **WHEN** the text is reloaded from disk
- **THEN** only the part that differs is replaced, the document is clean, and undo restores the previous text, including for multi-byte and emoji text

#### Scenario: Undo memory limit
- **WHEN** undo steps exceed 256 MB in total
- **THEN** the oldest steps are dropped but the newest step always stays

#### Scenario: Huge steps
- **WHEN** a 10 MB text goes through undo and redo
- **THEN** both complete correctly

### Requirement: Line endings and byte order mark survive
The system SHALL keep the line endings and any byte order mark of a file, changing only what the user edits.

#### Scenario: Windows endings
- **WHEN** the user presses Enter or pastes text in a file with CRLF endings
- **THEN** the new line break is CRLF, and pasted text takes the file's ending

#### Scenario: Mixed endings
- **WHEN** a file mixes CRLF, LF and lone CR and the user edits one line
- **THEN** all other bytes stay unchanged and undo restores the original exactly

#### Scenario: Line display
- **WHEN** lines are shown
- **THEN** no line includes its line ending, and a lone CR does not end a line

### Requirement: Safe on unusual text
The system SHALL stay responsive and correct on text at the edges.

#### Scenario: One megabyte line
- **WHEN** a document has a single line of one megabyte
- **THEN** it parses, typing and moving work, highlights are produced and undo restores the original

#### Scenario: Multi-character graphemes
- **WHEN** a grapheme cluster straddles an internal chunk boundary
- **THEN** cursor moves and deletes treat it as one unit

#### Scenario: Deep nesting
- **WHEN** the document nests very deeply
- **THEN** parsing, outline and word count finish without overflowing the stack

#### Scenario: Offsets
- **WHEN** an offset lies past the text or inside a character
- **THEN** it is clipped to a valid position

### Requirement: Auto-pairing
The system SHALL insert closing brackets and `$` and step over typed closers.

#### Scenario: Opener
- **WHEN** the user types `{` at an empty spot
- **THEN** `{}` appears with the cursor between, and typing `}` steps over the closer

#### Scenario: Before a word
- **WHEN** the user types `(` directly before a word
- **THEN** no closer is added

#### Scenario: Dollar
- **WHEN** the user types `$` after a backslash or directly after a word
- **THEN** no pair is made

#### Scenario: Selection and backspace
- **WHEN** an opener is typed with text selected
- **THEN** the text is wrapped, and backspace in an empty pair removes both characters

### Requirement: Multiple cursors
The system SHALL keep every cursor valid through typing, deleting and pasting.

#### Scenario: Typing at several cursors
- **WHEN** the user types at several cursors
- **THEN** each gets the text and offsets stay correct; cursors that become adjacent merge

#### Scenario: Select next occurrence
- **WHEN** the user repeats select-next-occurrence
- **THEN** each match is added until all are selected, and further requests change nothing

#### Scenario: Paste lines
- **WHEN** the pasted text has as many lines as there are cursors
- **THEN** each cursor receives one line

### Requirement: Read-only documents
The system SHALL refuse the user's edits in a read-only document while allowing edits from others.

#### Scenario: Typing in read-only
- **WHEN** the document is read-only and the user types
- **THEN** the text does not change and undo has nothing to undo

#### Scenario: Remote edit
- **WHEN** a remote edit arrives, read-only or not
- **THEN** it is applied, and local undo reverts only local edits around it

### Requirement: Word count
The system SHALL count the words a reader sees, across included files.

#### Scenario: LaTeX prose
- **WHEN** a document has comments, commands, citations, references, labels, verbatim blocks and math
- **THEN** only prose is counted in the body, headings and captions are counted separately, and inline and display math are counted apart

#### Scenario: Words with marks
- **WHEN** a word contains umlauts, hyphens or apostrophes
- **THEN** it counts as one word

#### Scenario: Includes
- **WHEN** a document includes other files, even cyclically
- **THEN** their words are counted once per reading order, the cycle ends, and files that cannot be read are listed as missing

#### Scenario: Typst
- **WHEN** the document is Typst
- **THEN** set rules, definitions, raw blocks and code are not counted, and prose, headings and captions are
