# citations-bib-files Specification

## Purpose
How `.bib` and Hayagriva `.yml` files are read, so that one damaged entry costs only itself and every mistake that would stop BibTeX or biber is shown with a position.

## Requirements

### Requirement: A broken entry loses only itself
The system SHALL read a `.bib` file in one pass without ever failing or panicking on damaged input; an entry whose brace or quote is never closed SHALL end where the next entry starts at the beginning of a line, and the entries around it SHALL still be read. Every reported range SHALL lie inside the text.

#### Scenario: Unclosed entry
- **WHEN** one entry lacks its closing brace and the next starts with `@article{` on a new line
- **THEN** the broken entry is reported and the next entry is read normally

#### Scenario: Damaged bytes
- **WHEN** a file is damaged byte by byte
- **THEN** reading it still returns, with all ranges inside the text

### Requirement: Mistakes that stop BibTeX are reported
The system SHALL report with a range: a missing comma between fields, a missing key, a missing equals sign, an unclosed quote or brace, an unknown `@string` macro (months are known without definition), a raw `&`, `%` or `#` in a text value. An `@string` defined in one declared bibliography SHALL be known in the files read after it.

#### Scenario: Raw ampersand
- **WHEN** a title field contains `Smith & Sons` without a backslash
- **THEN** a warning on that character says it needs a backslash or the build stops

#### Scenario: Links are exempt
- **WHEN** a `url` field or a value using `\url` or `\href` contains `&`, `%` or `#`
- **THEN** no warning is given

#### Scenario: Unknown macro
- **WHEN** a field uses a name no `@string` defines
- **THEN** a diagnostic says no `@string` defines it, so its text is missing

### Requirement: Syntax BibTeX accepts is accepted
The system SHALL accept `@string` with `#` concatenation, `@preamble`, `@comment`, entries delimited by braces or parentheses, nested braces, `"..."` values, lines starting with `%` outside entries as comments, CRLF line ends, a byte order mark, and non-ASCII text in keys and values.

#### Scenario: CRLF and Unicode
- **WHEN** a file uses CRLF line ends and umlauts
- **THEN** entries are read and ranges point at the right bytes

#### Scenario: At sign in a value
- **WHEN** a value contains `@` inside its braces
- **THEN** it is text and does not start a new entry

### Requirement: Legacy encodings are read
The system SHALL read a `.bib` file that is not valid UTF-8 as Windows-1252 and remember that it was, so that features that write into the file can refuse it.

#### Scenario: Latin-1 file
- **WHEN** a file contains the bytes of `m\xfcller` and `Gr\xfc\xdfe`
- **THEN** the key is muller with umlaut, the title reads `Grüße`, and the file is flagged as read as Windows-1252

### Requirement: Hayagriva files
The system SHALL read Hayagriva YAML entries: keys at the start of a line, indented fields, quoted or plain scalars, flow lists and block lists of names, `title` with `value`/`short`, and `parent` supplying the journal or book, and SHALL report with a line number a duplicate key, a tab used for indentation, a line that is not a key, and an entry with its fields on the same line.

#### Scenario: Entry fields
- **WHEN** an entry has `author: ["Doe, Jane", 'Roe, Rick']` and a `parent` with a title
- **THEN** the authors read as `Doe, Jane and Roe, Rick` and the parent title is the journal

#### Scenario: Mistakes
- **WHEN** a key is defined twice and a line is indented with a tab
- **THEN** each is reported at its line

### Requirement: Names and text are folded for search
The system SHALL turn TeX accents and commands in author, title and venue text into plain text and SHALL fold case and accents so that a search for `Muller` finds `Müller` and `M{\"u}ller` both ways.

#### Scenario: Umlauts
- **WHEN** an author is written `M{\"u}ller, Anna`
- **THEN** its display name is `Müller`, and a search for `muller` or `mueller` finds it
