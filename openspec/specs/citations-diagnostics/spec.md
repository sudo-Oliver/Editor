# citations-diagnostics Specification

## Purpose
Marks in the editor for what would go wrong in the PDF, found before LaTeX or Typst runs: missing keys and labels, duplicates, missing bibliography files, and entries or text that BibTeX or biber would mishandle.

## Requirements

### Requirement: Unknown citation key is an error
The system SHALL mark a cited key that no declared bibliography or `\bibitem` defines as an error; when only the case differs it SHALL say which key exists. It SHALL NOT mark any key while a declared bibliography is missing or remote, since that file could hold any key.

#### Scenario: Typo and case
- **WHEN** a document cites `typo2024` and `Known` while the bibliography has `known`
- **THEN** typo2024 is an error saying no bibliography has it, and Known is an error saying it differs in case

#### Scenario: Incomplete bibliographies
- **WHEN** a `\bibliography` argument names a file that does not exist
- **THEN** that name is marked "There is no bibliography", and no cited key is marked unknown

### Requirement: Unknown label is a warning
The system SHALL mark a reference to an undefined label as a warning saying the PDF shows ??, except when an `\externaldocument` file (xr) is missing its `.aux`, in which case these warnings are not shown, since the label could be there. A Typst `@name` that is neither entry nor label SHALL be an error.

#### Scenario: Missing label
- **WHEN** a document has `\ref{nowhere}` with no such label
- **THEN** a warning is shown on the name

### Requirement: Duplicate labels are errors everywhere
The system SHALL mark a label defined more than once as an error at each definition, naming where the other is.

#### Scenario: Two chapters
- **WHEN** `main.tex` and `two.tex` both define `sec:a`
- **THEN** both definitions are marked, and each message ends with the place of the other, such as `Also at main.tex:7.`

### Requirement: Label before caption
The system SHALL warn on a `\label` that stands before the `\caption` of its float.

#### Scenario: Early label
- **WHEN** a figure has its label first and its caption after
- **THEN** a warning says the reference would give the section number and to move the label after the caption

### Requirement: Bibliography file problems
The system SHALL report parser problems of a bibliography (see citations-bib-files) at their place, a key defined twice (an error, with the position of the first), keys that differ only in case (a warning, since BibTeX takes them for one), `crossref` or `xdata` to a missing entry (a warning), and `crossref` cycles (an error).

#### Scenario: Duplicates across files
- **WHEN** `b.bib` defines `same` which `a.bib` already defines
- **THEN** a diagnostic in `b.bib` says the key is already defined at `a.bib:1`

#### Scenario: Cycle
- **WHEN** two entries cross-reference each other
- **THEN** each is reported as an error because its inheritance leads back to it

#### Scenario: Case only
- **WHEN** `a.bib` has `Case` and `b.bib` has `case`
- **THEN** the second is a warning that the keys differ only in case

### Requirement: Entries a style would drop
For BibTeX and biber (not Typst) the system SHALL warn on an entry that lacks fields its type prints (for example an article without author, title, journal or year; biblatex accepts `date` and `journaltitle`).

#### Scenario: Incomplete article
- **WHEN** an `@article` has no author, title, journal or year
- **THEN** a warning lists the missing fields and says the program leaves the entry out

### Requirement: Same work under two keys
The system SHALL give a hint, on both entries, when two entries have the same DOI or, with a title of at least 12 characters, the same folded title and year.

#### Scenario: Same title and year
- **WHEN** `dup1` and `dup2` differ only in title capitalization
- **THEN** each gets a hint naming the other and its line

### Requirement: Text that BibTeX or biber would mangle
The system SHALL hint at unprotected capitals (such as GPU) in titles when the backend is classic BibTeX without biblatex, at non-ASCII text with the BibTeX backend, and at TeX accent escapes with biber, and SHALL warn for a non-UTF-8 file with biber. It SHALL give none of these hints for Typst.

#### Scenario: Acronym in a BibTeX title
- **WHEN** a title contains `GPU` outside braces and the backend is BibTeX
- **THEN** a hint suggests protecting it with braces

### Requirement: Marks shown only for current text
The system SHALL show these marks as editor marks of one source, replacing the previous set, only for a document whose text is still the one the index read.

#### Scenario: Typing during a rebuild
- **WHEN** a document was edited after the text was handed to the background rebuild
- **THEN** its marks are not replaced until a rebuild of the newer text finishes
