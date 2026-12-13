# build-engines Specification

## Purpose
How a document becomes a PDF: which compiler runs for which file, with which safety flags, and how a running build is stopped or limited.

## Requirements

### Requirement: Engine follows the file type
The system SHALL pick the compiler from the main file's ending unless the project names an engine in `.editor.toml`: `.typ` uses Typst, `.md` and `.markdown` use Pandoc with the Typst PDF engine, and `.tex` or `.latex` use pdfLaTeX, or Tectonic when neither latexmk nor pdflatex can be found. A Markdown deck uses Slidev instead.

#### Scenario: LaTeX with a TeX distribution
- **WHEN** the main file is `paper.tex` and latexmk or pdflatex is found
- **THEN** the build runs pdfLaTeX

#### Scenario: LaTeX without a TeX distribution
- **WHEN** the main file is `paper.tex` and neither latexmk nor pdflatex is found
- **THEN** the build runs Tectonic

#### Scenario: Engine named by the project
- **WHEN** `.editor.toml` says `engine = "lualatex"`
- **THEN** the build uses LuaLaTeX whatever the file ending guessed

#### Scenario: Unknown file type
- **WHEN** the main file ends in something else, such as `.txt`
- **THEN** no build starts and the status says there is no compiler for that file

### Requirement: LaTeX runs without shell escape and without project scripts
The system SHALL run LaTeX with shell escape off, with file-line errors and SyncTeX on, and SHALL ignore `latexmkrc` files of the project when latexmk runs, because they can run commands.

#### Scenario: A project with a latexmkrc
- **WHEN** a project contains a `latexmkrc` that runs a command
- **THEN** the build does not run that command

#### Scenario: Tectonic is untrusted
- **WHEN** Tectonic builds a document
- **THEN** it runs in its untrusted mode and writes SyncTeX data

### Requirement: Bibliographies, indexes and glossaries are built when needed
The system SHALL run a bare LaTeX pass for ordinary edits and SHALL switch to latexmk when the last run left work only latexmk does: BibTeX or Biber for citations, or an index, glossary or nomenclature. The first build of a project goes to latexmk at once. LaTeX SHALL be repeated up to three times while its log asks for a rerun.

#### Scenario: A new citation
- **WHEN** a document gains a `\cite` of a key that the last bibliography run did not see
- **THEN** the build runs latexmk so the bibliography is refreshed

#### Scenario: Biber and BibTeX
- **WHEN** a document uses biblatex with Biber, or natbib with BibTeX
- **THEN** the matching program runs and the citations resolve

#### Scenario: Glossary and nomenclature
- **WHEN** a document uses `glossaries` or `nomencl`
- **THEN** the glossary and nomenclature lists are filled in the PDF

#### Scenario: Bibliography complaint without a document error
- **WHEN** latexmk fails only because BibTeX complained, LaTeX's log has no error, and a fresh PDF exists
- **THEN** the build counts as successful and the bibliography problems are listed as warnings

### Requirement: One build at a time, newest wins
The system SHALL run one build at a time. Starting a build SHALL cancel the running one, and a cancelled build SHALL end its compiler and everything the compiler started.

#### Scenario: A second build starts
- **WHEN** a build is running and another is started
- **THEN** the first is stopped and reports it was cancelled, and the second runs

#### Scenario: A left-behind program
- **WHEN** a compiler ends but a program it started keeps the output pipes open
- **THEN** the build waits at most two seconds for the pipes and then ends that program, so later builds are not blocked

### Requirement: A build that runs too long is stopped
The system SHALL stop a compiler run after 15 minutes and report that it ran that long and was stopped.

#### Scenario: Runaway compiler
- **WHEN** a compiler runs for 15 minutes
- **THEN** it is stopped and the diagnostics say the tool ran for 15 minutes and was stopped

### Requirement: A missing compiler is reported, not guessed
The system SHALL report a missing compiler as an error saying it is not installed, and the explanation SHALL offer to open the setup for that language.

#### Scenario: Typst is missing
- **WHEN** a `.typ` file builds and `typst` cannot be found
- **THEN** the diagnostics say "typst is not installed." and the explanation is "Typst is not set up yet" with an install fix

### Requirement: Handouts and scripts need a fitting engine
The system SHALL build a handout only with pdfLaTeX, LuaLaTeX, Typst or Slidev, and a lecture script only with pdfLaTeX, LuaLaTeX or Typst, and SHALL otherwise fail with a message saying so.

#### Scenario: Handout with Tectonic
- **WHEN** a handout is requested while Tectonic is the engine
- **THEN** the build fails with a message that a handout needs Beamer slides built with pdfLaTeX or LuaLaTeX, Typst or Slidev
