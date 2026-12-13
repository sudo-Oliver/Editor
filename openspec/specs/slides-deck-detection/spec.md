# slides-deck-detection Specification

## Purpose
Decide whether a main file is a slide deck, so that slide features (slide view, slide commands, presenting) show for decks and never for papers. The user can override the guess per file.

## Requirements

### Requirement: Beamer and other LaTeX slide classes are decks
The system SHALL treat a LaTeX main file as a deck when its first `\documentclass`, before `\begin{document}`, loads `beamer` or `ltx-talk`. Class options MAY run over several lines and contain braces or comments. The system SHALL also treat the file as a deck when its class is a `.cls` file beside it that loads a slide class with `\LoadClass` or `\LoadClassWithOptions`.

#### Scenario: Beamer with multi-line options
- **WHEN** a `.tex` file has `\documentclass[aspectratio=169,\n  10pt]{beamer}`
- **THEN** the file is a deck

#### Scenario: A university class built on Beamer
- **WHEN** the main file uses `\documentclass{uniclass}` and `uniclass.cls` beside it contains `\LoadClass{beamer}`
- **THEN** the file is a deck

#### Scenario: A paper
- **WHEN** the first `\documentclass` is `article`, or `beamer` appears only in a comment or after `\begin{document}`
- **THEN** the file is not a deck

### Requirement: Typst decks are found by page paper or slide package
The system SHALL treat a Typst main file as a deck when its code (comments ignored) sets a `paper` starting with `presentation-`, or imports a slide package from `@preview/` (touying, polylux, minideck, slydst, diatypst, typslides, presentate, slipst, or a package whose name starts with `touying-` or `polylux-`). The system SHALL apply the same test to project `.typ` files that the main file imports or includes, one level deep.

#### Scenario: Presentation paper
- **WHEN** a `.typ` file contains `#set page(paper: "presentation-16-9")`
- **THEN** the file is a deck

#### Scenario: Template of the project
- **WHEN** `main.typ` imports `"theme.typ"` and `theme.typ` sets a presentation paper
- **THEN** `main.typ` is a deck

#### Scenario: Commented-out setting
- **WHEN** the presentation paper appears only inside a `//` or `/* */` comment
- **THEN** the file is not a deck

### Requirement: Slidev decks are found by Slidev-only signs
The system SHALL treat a Markdown file as a Slidev deck when its headmatter has a key only Slidev gives meaning to (a `theme` counts only when it names a Slidev theme or a local path), or when a `package.json` beside it or up to three folders above uses `@slidev/cli` and the file is `slides.md`, a file the package scripts name, or a file that starts with frontmatter or splits slides with `---`. README files, changelogs and other plain Markdown SHALL NOT be decks.

#### Scenario: Slidev theme in the headmatter
- **WHEN** a Markdown file begins with `---\ntheme: seriph\n---`
- **THEN** it is a Slidev deck

#### Scenario: Other tools' front matter
- **WHEN** a Markdown file has `layout: post` front matter, or `theme: Warsaw` (a Pandoc Beamer theme), or reveal.js keys such as `theme: black`
- **THEN** it is not a deck

#### Scenario: slides.md without Slidev installed
- **WHEN** `slides.md` sits next to a `package.json` that does not mention Slidev
- **THEN** it is plain Markdown

### Requirement: The user can override the guess per file
The system SHALL let the user set a file's type to Slides or Text (View > Document type), saved per file in the `[modes]` section of `.editor.toml`. A stored mode SHALL win over the guess in both directions. The system SHALL NOT start the mode question again once a file has a stored mode.

#### Scenario: Forcing slides
- **WHEN** a Typst file with no slide marks is set to Slides
- **THEN** the PDF shows as slides and slide commands appear for it

#### Scenario: A text PDF that has only slide pages
- **WHEN** the guess says text, the file has no stored mode, and its PDF has at least three pages that are all landscape at 16:9, 16:10 or 4:3
- **THEN** a bar asks "This looks like slides. Show it as slides?" with the answers "No, it is text" and "Slides", and either answer is stored

### Requirement: Slide features show only for decks
The system SHALL show slide commands, menu entries, palette entries (group "Slides"), the slide view and the outline's slide pictures only when the main document is a deck and the active file is part of its source. A paper SHALL see none of them. Shift+F5 on a paper SHALL present as F5 does.

#### Scenario: Paper open
- **WHEN** the active document is an `article`
- **THEN** no slide command, handout entry or slide palette group is offered

#### Scenario: Other file type in the deck's folder
- **WHEN** a Beamer deck is the main document and the active file is a `.md` file
- **THEN** the Beamer slide commands are not offered for that file
