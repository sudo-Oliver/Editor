# slides-handout-script Specification

## Purpose
Build a handout (one page per slide) and a lecture script from a deck's own source without ever changing the user's files.

## Requirements

### Requirement: Handout and script entries show only when the deck can make them
The system SHALL show File > Handout (PDF) for a deck built with pdfLaTeX or LuaLaTeX, for Slidev, and for a Typst deck that reads `sys.inputs` key `handout` (itself or through a project file it imports). It SHALL show Script (PDF) for a Beamer deck, or a Typst deck that reads the input `mode`. Other documents SHALL see neither entry.

#### Scenario: Typst deck without handout support
- **WHEN** a Typst deck never reads `sys.inputs.at("handout")`
- **THEN** no handout entry is offered

### Requirement: The handout is built from a file of its own
The system SHALL build a LaTeX handout as `<main>-handout.pdf` in the `.build` folder from a generated file that passes the `handout` option to Beamer and then inputs the deck. For Typst it SHALL compile with `--input handout=true`. The user's source SHALL stay byte-identical. The deck's next build SHALL keep the handout file.

#### Scenario: Overlays collapse
- **WHEN** a frame has three overlay steps
- **THEN** the handout has one page for it, with every step shown

#### Scenario: Source untouched
- **WHEN** a handout is built
- **THEN** the main file on disk has exactly the same bytes as before

### Requirement: The script is the deck as an article
The system SHALL build the script as `<main>-script.pdf` by loading `beamerarticle` on an `article` in place of whatever class the deck names, or for Typst with `--input mode=script`, so the text outside frames appears with the slides in it.

#### Scenario: Text around frames
- **WHEN** a lecture has prose between its frames and the script is built
- **THEN** the prose appears in the script but not in the slides

### Requirement: Unsupported engines refuse with a message
The system SHALL fail a handout build that is not pdfLaTeX, LuaLaTeX, Typst or Slidev with "A handout needs Beamer slides built with pdfLaTeX or LuaLaTeX, Typst or Slidev slides.", and a script build outside pdfLaTeX, LuaLaTeX and Typst with a similar message.

#### Scenario: Tectonic deck
- **WHEN** a handout is asked for a deck built with Tectonic
- **THEN** the build fails with that message and no file is written

### Requirement: Saving a handout asks where
The system SHALL save the finished handout or script PDF to a place the user chooses and say where it went. A failed build SHALL say "The handout did not build." (or script) with the first compiler error.

#### Scenario: Build error
- **WHEN** the handout build has a compile error
- **THEN** the error text is shown and no file dialog opens
