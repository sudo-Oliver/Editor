# citations-adding-entries Specification

## Purpose
How a new bibliography entry (from an add-on, such as a reference manager) enters the project's own bibliography without changing anything the user wrote, without duplicating a work, and with a key that never changes afterwards.

## Requirements

### Requirement: Existing text is never rewritten
The system SHALL add an entry only by appending it to the end of the target bibliography, with one empty line between and the file's own line-end style (LF or CRLF), leaving every byte before it unchanged. It SHALL NOT change the document's citation style, preamble or cite commands.

#### Scenario: Appending
- **WHEN** an entry is added to a file with hand-made content and CRLF line ends
- **THEN** the old text is identical, a blank line separates the new entry, and the new entry uses CRLF

#### Scenario: Empty file
- **WHEN** the target file is empty or does not exist yet
- **THEN** the entry alone becomes its content

### Requirement: The target file
The system SHALL add to the first declared `.bib` file of the project that exists inside the project and is not kept by a reference manager (see citations-managed-bib). If the project declares a bibliography that does not exist yet and no other target is possible, the first entry SHALL create it where TeX or Typst would look for it, inside the project only.

#### Scenario: Managed files are skipped
- **WHEN** the only declared `.bib` is a managed file
- **THEN** adding fails with a message instead of writing to it

#### Scenario: Only Hayagriva
- **WHEN** the project's bibliography is a `.yml` file
- **THEN** adding fails with a message asking for a `.bib` file in `#bibliography`

#### Scenario: No bibliography at all
- **WHEN** the document declares no bibliography
- **THEN** adding fails with a message saying which line to add, and nothing is written

### Requirement: A file that is not UTF-8 is refused
The system SHALL refuse to add to a target that was read as Windows-1252, telling the user to save it as UTF-8 first, so the file is never garbled.

#### Scenario: Latin-1 target
- **WHEN** the target file is not valid UTF-8
- **THEN** nothing is written and the message names the file

### Requirement: The same work is never added twice
The system SHALL answer with the existing key and not write when the project already holds the same work, found by the key (ignoring case), the DOI (ignoring case and the `https://doi.org/` prefix), or the folded title (at least 12 characters) with the same year. It SHALL also check the target file as it is now, which may be newer than the index.

#### Scenario: By DOI
- **WHEN** an entry arrives with a DOI that an entry of the project has, written as a URL
- **THEN** the answer is "not added" with the project's key and the reason DOI

#### Scenario: By title and year
- **WHEN** an entry has the same title apart from case and braces, and the same year
- **THEN** the answer is the existing key, reason title and year

#### Scenario: Entry still unread by the index
- **WHEN** the work was just written into the target file and the index has not read it yet
- **THEN** it is still found as existing

### Requirement: Keys never change once given, and are never reused
The system SHALL keep the key the work is cited under when it is free. When the requested key belongs to another work (different DOI, or a clearly different title), it SHALL give the new work a key of its own and leave the old key with its work. A key already cited that no entry has SHALL be kept as given.

#### Scenario: Key taken by another work
- **WHEN** an entry asks for `kim2020data`, which belongs to a work with another DOI
- **THEN** it is added under a new key such as `kim2020something`

#### Scenario: Cited but missing key
- **WHEN** a document cites `fehlt2024` and an entry is added for that key
- **THEN** the entry is written with exactly that key

### Requirement: Keys from a schema
The system SHALL make a new key from the schema `citation_key` of `.editor.toml`, default `{author}{year}{word}`: the lowercase ASCII last name of the first author (else first editor, else `anon`), the year from `year` or `date`, and the first meaningful title word, with `{Author}` and `{Word}` capitalized. Accents become plain letters (`ü` as `ue`), a `von` prefix is dropped, and characters keys cannot contain are removed. When the key is in use it SHALL add `a`, `b`, and on through `z` then `aa`, as BibTeX labels do.

#### Scenario: Default schema
- **WHEN** an entry is by `M{\"u}ller, Anna`, year 2024, titled `The Theory of Everything`
- **THEN** the key is `mueller2024theory`

#### Scenario: Collision
- **WHEN** `kim2020data` and `kim2020dataa` exist
- **THEN** the next key is `kim2020datab`

### Requirement: Fields match the backend
The system SHALL write the entry in the fields the project's backend reads, with values exactly as written (braces, `@string` names and all). For biber and Typst the fields stay as they are. For BibTeX, `journaltitle`, `location`, `date` and the like SHALL be renamed (`journal`, `address`, `year` and `month`; `institution` to `school` for theses) so the style does not leave them out.

#### Scenario: BibTeX project
- **WHEN** an `@online` entry with `journaltitle`, `location` and `date = {2021-03-04}` is added to a BibTeX project
- **THEN** it is written as `@misc` with `journal`, `address`, `year = {2021}` and `month = mar`

#### Scenario: biblatex project
- **WHEN** the same entry is added to a biber project
- **THEN** its fields stay as written

### Requirement: Declaring a new bibliography file
The system SHALL add a bibliography file to a document only the way the document already declares them: a new `\addbibresource` line after the last one, a name appended to the `\bibliography` list, or a path added to the `#bibliography` array (a single path becomes an array). It SHALL change nothing else, do nothing if the file is already declared, and refuse a document with no bibliography.

#### Scenario: biblatex
- **WHEN** a document has `\addbibresource{refs.bib}` and a commented `\addbibresource{old.bib}` after it
- **THEN** `\addbibresource{references.bib}` goes right after the first, and the comment stays

#### Scenario: Typst single path
- **WHEN** `#bibliography("refs.bib", style: "apa")` gets another file
- **THEN** it becomes `#bibliography(("refs.bib", "references.bib"), style: "apa")`

### Requirement: Writes are reported
The system SHALL answer an add request with the key, the file, whether it was added, and the reason when not. It SHALL answer "still being read" and add nothing if the index is not ready yet.

#### Scenario: Not ready
- **WHEN** an add arrives before the first index finished
- **THEN** an error asks to try again in a moment
