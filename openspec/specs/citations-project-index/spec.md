# citations-project-index Specification

## Purpose
How the editor works out which files make one document and which bibliographies it uses, and keeps one searchable index of entries and labels that is rebuilt in the background after edits.

## Requirements

### Requirement: Only declared bibliographies count
The system SHALL take entries from the bibliographies the document's files declare, found where LaTeX, BibTeX, biber or Typst would find them, and not from other `.bib` files in the folder.

#### Scenario: Declared files only
- **WHEN** a thesis declares `refs/a.bib` and `refs/extra.bib` and the folder also holds an undeclared `unused.bib`
- **THEN** the index holds the entries of the two declared files and none of `unused.bib`

#### Scenario: No declaration
- **WHEN** no file of the project declares any bibliography
- **THEN** every `.bib` file of the project counts

### Requirement: Open text wins over the disk
The system SHALL read the text of open documents, saved or not, instead of the file on disk, for sources, bibliographies and included files.

#### Scenario: Unsaved bibliography edit
- **WHEN** an open `.bib` file holds an entry that is not saved yet
- **THEN** the index has that entry and not the one on disk

### Requirement: The main file and includes
The system SHALL follow `\input`, `\include`, `\subfile`, `\import`, `\subimport` and Typst `#include` recursively from the main file, each file once, trying names as TeX does (the folder of the main file first, then the including file's folder; `\input` tries `.tex` first). The main file SHALL be the one the build compiles, or the one named by the active file's `% !TEX root =` comment or subfiles class.

#### Scenario: Root comment
- **WHEN** the active file is `book/ch1.tex` starting with `% !TEX root = main.tex`
- **THEN** `book/main.tex` is the main file, and its bibliography and the labels of `ch1.tex` are known

#### Scenario: Cycles
- **WHEN** two files include each other
- **THEN** each is read once and the index is still built

### Requirement: Bibliography resolution and backend
The system SHALL resolve each declared bibliography to a file in the folder of the main file (Typst: the declaring file), then among the bibliographies of the TeX installation, and SHALL decide the backend (BibTeX, biber, or Typst) from the packages, so that checks match the program that will read the file. A system bibliography that cannot be read here, a URL or a non-BibTeX format SHALL NOT be reported as missing.

#### Scenario: Backend
- **WHEN** a document loads biblatex without `backend=bibtex`
- **THEN** the backend is biber

#### Scenario: Cross-references among entries
- **WHEN** an entry has `crossref` to a proceedings entry
- **THEN** it inherits the venue and year it lacks from the parent

### Requirement: Labels with numbers
The system SHALL keep every definition of each label with file, line, environment and caption (duplicates are kept), and SHALL fill the number and page of a label from the `.aux` files of the last build, including those named by `\@input`, and know the labels of `\externaldocument` files with their prefix.

#### Scenario: Numbers from the build
- **WHEN** the last build wrote `\newlabel{fig:x}{{2.1}{14}}` in a chapter's `.aux`
- **THEN** label fig:x has number 2.1 and page 14

#### Scenario: External document
- **WHEN** `\externaldocument[S-]{supp}` names an `.aux` that exists with label `tab:s`
- **THEN** `S-tab:s` is a known label

### Requirement: Search
The system SHALL search entries so that every word of the query must match some field (key, author, year, title, venue), ranking a key match first, and an empty query lists entries ordered by author and year.

#### Scenario: Several fields
- **WHEN** the query is `attention 2017`
- **THEN** the entry whose title has attention and whose year is 2017 is found

#### Scenario: No match
- **WHEN** the query matches nothing
- **THEN** the result is empty

### Requirement: Same author and year get letters
The system SHALL show the letter suffix (such as `2024a`) the build gave to entries with the same author and year, taken from the `.bbl` of the last build, and until then guess by key order.

#### Scenario: The build decides
- **WHEN** the `.bbl` assigns `2024a` to the entry whose key sorts second
- **THEN** that entry shows `Müller 2024a`

### Requirement: Rebuilt off the main thread, only what changed
The system SHALL rebuild the index in the background about 200 ms after an edit, a change from outside, a tab switch or a build, never twice at once, reading again only files whose text changed, so that editing a chapter keeps the parsed entries of the bibliographies.

#### Scenario: Chapter edit
- **WHEN** only a chapter text changes
- **THEN** the entries are reused, and the new labels of the chapter are known

#### Scenario: Bibliography edit
- **WHEN** a declared `.bib` changes
- **THEN** its entries are read again and entries it no longer has are gone
