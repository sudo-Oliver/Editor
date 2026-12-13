# agent-bridge-edits Specification

## Purpose
How an agent changes the text through the bridge (`patch_unit`) without damaging the document: balance guards, cite-key guard, dry runs, one undo step, and suggestions the person decides on.

## Requirements

### Requirement: A patch is addressed by section or lines
The system SHALL apply a patch to the unit named by `sec:<file>#<title>` or `lines:<file>:<from>-<to>` (lines count from 1), in the mode replace, append, insert_before or insert_after, with replace as the default. Any other address kind or mode SHALL be refused with a message listing the known ones. A title that matches several sections SHALL be refused as ambiguous and list the candidates.

#### Scenario: Ambiguous section
- **WHEN** a patch addresses `sec:Methods` and two files have a section "Methods"
- **THEN** the answer says the title is ambiguous and lists the addresses, and nothing changes

#### Scenario: Lines out of range
- **WHEN** a patch addresses `lines:main.tex:50-60` and the file has 40 lines
- **THEN** the answer says the file has 40 lines and nothing changes

#### Scenario: Unknown mode
- **WHEN** a patch uses the mode `delete`
- **THEN** the answer is an error naming replace, append, insert_before and insert_after

### Requirement: Unbalanced edits are refused
For LaTeX and Typst files the system SHALL refuse a patch whose new text leaves a different number of open `{`, `[` (Typst only), `\begin` against `\end` (LaTeX), or an odd number of unescaped `$`, than the text it replaces. Comments (`%` in LaTeX, `//` in Typst) and escaped characters SHALL not count. A refused patch SHALL leave the document unchanged.

#### Scenario: Open brace
- **WHEN** a patch inserts `\emph{b` with no closing brace
- **THEN** the answer says "{ and } do not match in the new text" and "Nothing changed."

#### Scenario: Open environment
- **WHEN** a patch inserts `\begin{itemize}\n\item a` without `\end{itemize}`
- **THEN** the patch is refused and nothing changes

#### Scenario: Open dollar sign
- **WHEN** a patch inserts `costs $5`
- **THEN** the answer says a $ is left open and nothing changes

#### Scenario: Balanced replacement of an environment name
- **WHEN** a patch replaces `\begin{a}` with `\begin{b}`
- **THEN** the guard accepts it, because the counts stay the same

#### Scenario: Brace inside a comment
- **WHEN** the new text is `costs \$5 % { comment`
- **THEN** the guard accepts it

### Requirement: Unknown cite keys are refused
The system SHALL refuse a patch in a LaTeX or Typst file whose new text cites a key that the bibliography does not have, unless the same key was already in the text being replaced. The answer SHALL name the missing keys and say nothing changed. The wildcard `*` SHALL not count as a key. While the bibliography is still being read, a patch that cites anything SHALL be refused with a message to try again.

#### Scenario: Invented key
- **WHEN** a patch inserts `\cite{smith2099}` and no entry has that key
- **THEN** the answer is "Not in the bibliography: smith2099. Nothing changed." and the text is unchanged

#### Scenario: Key already present
- **WHEN** a patch replaces a paragraph that cites `knuth84` with a paragraph that still cites `knuth84`, and `knuth84` is no longer in the bibliography
- **THEN** the cite guard does not refuse for that key

#### Scenario: Bibliography not ready
- **WHEN** a patch with a citation arrives before the bibliography has been read
- **THEN** it is refused with "still being read" and nothing changes

### Requirement: Dry run changes nothing
The system SHALL, when `dry_run` is true, run all checks and answer "dry run, ok" with a summary of lines removed and added, without touching any document.

#### Scenario: Dry run of a valid patch
- **WHEN** an agent patches with `dry_run` true and the patch passes the guards
- **THEN** the answer starts "dry run, ok" and the buffer is unchanged

#### Scenario: Dry run of an invalid patch
- **WHEN** an agent patches with `dry_run` true and the new text leaves a brace open
- **THEN** the same refusal as a real patch is returned

### Requirement: An applied patch is unsaved and one undo step
The system SHALL apply a valid patch to the open buffer (opening the file if needed) as a single undo step and SHALL leave the file unsaved, so the person sees it and can undo it with one Undo.

#### Scenario: Undo
- **WHEN** an agent patches a section and the person presses Undo once
- **THEN** the whole patch is reverted

#### Scenario: Read-only document
- **WHEN** the target file is read-only in the editor
- **THEN** the patch is refused with "The file is read-only."

### Requirement: A patch based on stale text is refused
The system SHALL refuse to apply a patch if the buffer no longer matches the text the patch was computed against.

#### Scenario: The file changed meanwhile
- **WHEN** the buffer differs from the text read when the patch was checked
- **THEN** the answer says the file changed meanwhile and to read the unit again

### Requirement: A suggested patch waits for the person
The system SHALL, when `suggest` is true, show the change as blocks in a read-only review (old lines struck red, new lines green) and leave the file unchanged until the person accepts or rejects each block. It SHALL refuse a second suggestion or review for a file that already has one open, and SHALL refuse a suggestion that changes nothing or is too large to review.

#### Scenario: Suggest
- **WHEN** an agent patches with `suggest` true
- **THEN** the answer says how many blocks are shown, the document text is unchanged, and accepting a block applies only that block as one undo step

#### Scenario: Suggestion already open
- **WHEN** a suggestion is open for `main.tex` and an agent suggests again for it
- **THEN** it is refused until the person has decided

#### Scenario: Outside change ends the review
- **WHEN** the document changes outside the review while blocks are open
- **THEN** the next decision ends the review with "The document changed during the review, so the review ended." and nothing stale is applied

### Requirement: Verify checks quotes, keys and labels
The system SHALL answer `verify` with one line per item: a quote as FOUND with its section address and lines or NOT IN THE TEXT with the nearest section, a key as ok with authors and year or NOT IN THE BIBLIOGRAPHY (with a case-insensitive suggestion), and a label as ok or NOT DEFINED. It SHALL refuse a call that gives no quotes, keys or labels. Key checks SHALL wait while the bibliography is being read.

#### Scenario: Quote not in the text
- **WHEN** an agent verifies a quote that appears in no section
- **THEN** the line says NOT IN THE TEXT and names the nearest section

#### Scenario: Key with wrong case
- **WHEN** an agent verifies `Knuth84` and the bibliography has `knuth84`
- **THEN** the line says NOT IN THE BIBLIOGRAPHY and suggests `knuth84`

#### Scenario: Empty verify
- **WHEN** an agent calls verify with nothing to check
- **THEN** the answer is an error asking for quotes, keys or labels
