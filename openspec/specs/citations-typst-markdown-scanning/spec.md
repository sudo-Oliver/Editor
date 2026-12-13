# citations-typst-markdown-scanning Specification

## Purpose
How the editor reads citations, references, labels, bibliographies and includes from Typst and Markdown documents.

## Requirements

### Requirement: Typst at-references are cites or refs
The system SHALL read `@name` in Typst markup, `#cite(<key>)`, `#cite(label("key"))` and `#ref(<name>)`, and treat a bare `@name` as either a bibliography key or a label, whichever exists.

#### Scenario: Forms
- **WHEN** Typst text has `@smith2020`, `@jones[p. 5]`, `#cite(<vaswani2017>, form: "prose")` and `#cite(label("lamport94"))`
- **THEN** smith2020 and jones are read as either-kind names, and vaswani2017 and lamport94 as cites

### Requirement: Typst non-references are skipped
The system SHALL NOT read an `@` that follows a letter or digit (an email), a backslash-escaped `@`, text in raw blocks or inline raw, line and block comments, or math.

#### Scenario: Email and raw
- **WHEN** the text has `olli@example.org`, `` `@raw` ``, `// @comment` and `$ x = @notref $`
- **THEN** none of those is read

### Requirement: Typst labels and context
The system SHALL read `<label>` definitions and tell which heading, figure or equation each belongs to, with the heading title or figure caption.

#### Scenario: Label owners
- **WHEN** a heading, a figure with a caption, and an equation each end with a label
- **THEN** the labels have env heading, figure and equation, and the heading and figure carry their title or caption

### Requirement: Typst bibliographies and includes
The system SHALL read every path in `#bibliography("a.bib")` or `#bibliography(("a.bib", "b.yml"))` and every `#include "file.typ"`, also after `let x = include`.

#### Scenario: Array of files
- **WHEN** a document has `#bibliography(("refs.bib", "more.yml"), title: "Sources")`
- **THEN** both files are read as bibliographies, and the Typst bibliography reader accepts BibTeX and Hayagriva

### Requirement: Markdown citations
The system SHALL read Pandoc citations in Markdown: keys inside `[@a; -@b, p. 3]` brackets, and bare `@key` in text only when the document declares a bibliography in its front matter (otherwise `@olli` is a mention, as in a README). It SHALL NOT read an email address, text in code spans or blocks, or math. It SHALL read `bibliography:` from the front matter, as a string, inline list or block list.

#### Scenario: Mention without a bibliography
- **WHEN** Markdown without a bibliography says `Thanks @olli.`
- **THEN** no key is read

#### Scenario: Brackets and code
- **WHEN** Markdown has `[@smith2020; -@jones, p. 3]`, `` `[@a]` `` and `$x [@d]$`
- **THEN** smith2020 and jones are read and the keys in code and math are not

#### Scenario: Front matter
- **WHEN** front matter has `bibliography: ["refs.bib", more.json]`
- **THEN** refs.bib is a BibTeX bibliography and more.json is flagged as a foreign format that is not checked
