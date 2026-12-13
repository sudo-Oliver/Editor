# build-diagnostics Specification

## Purpose
How compiler output becomes located errors and warnings, each with a plain explanation and, where safe, a one-click fix.

## Requirements

### Requirement: Errors are located in the source
The system SHALL turn compiler output into diagnostics with severity, message, file, line and, where the compiler gives it, column and length. It SHALL read LaTeX's `.log`, and Typst's, Tectonic's, Pandoc's and Slidev's own messages.

#### Scenario: LaTeX error
- **WHEN** LaTeX reports `./main.tex:12: Undefined control sequence`
- **THEN** the diagnostic points at line 12 of `main.tex`, and keeps the source text TeX had read

#### Scenario: Error in an included file
- **WHEN** an error happens inside a file loaded with `\input`
- **THEN** the diagnostic names that file, not the main file

#### Scenario: Windows paths
- **WHEN** a TeX log names a file as `C:/Users/me/paper/main.tex:7:`
- **THEN** it is read as a file and line, not cut at the drive colon

#### Scenario: Typst error
- **WHEN** Typst prints an error with a location, a hint and a marked span
- **THEN** the diagnostic has file, line, a one-based column, the hint text, and the span length

### Requirement: Only the cause is listed
The system SHALL drop TeX's "Emergency stop" and "Fatal error occurred" lines when a real cause error is also there, and SHALL drop only the "Fatal error" line when it is the only error besides an emergency stop.

#### Scenario: Cause and consequence
- **WHEN** the log holds an undefined command and then "Emergency stop"
- **THEN** only the undefined command is listed

### Requirement: Warnings that matter are kept
The system SHALL list LaTeX, package and class warnings with their input line, and overfull and underfull box messages, as warnings, never as errors.

#### Scenario: Overfull box
- **WHEN** the log has an `Overfull \hbox` message at lines 30--31
- **THEN** a warning on line 30 is listed and the build still counts as successful

### Requirement: A failure always has a message
The system SHALL add one error to the list when a build failed without any parsed error, using latexmk's collected error summary if there is one, else the first non-empty line of the compiler's error output, else "The build failed. See the log."

#### Scenario: Unparsed failure
- **WHEN** a compiler exits with failure and prints nothing the parser knows
- **THEN** one error with the first line of its output is shown

### Requirement: Common mistakes get a plain explanation
The system SHALL give an explanation, a title and a hint in plain words for frequent LaTeX and Typst errors, without requiring the user to know TeX. This covers undefined commands and environments, unmatched braces and `\begin`/`\end`, special characters misused, missing files, undefined citations and references, and common Typst errors.

#### Scenario: Misspelled command
- **WHEN** TeX stops at an undefined command that is one or two typing mistakes away from a known command
- **THEN** the hint says "Did you mean" that command

#### Scenario: Citation not in the bibliography
- **WHEN** LaTeX warns that a citation is undefined
- **THEN** the explanation says the citation is not in the bibliography and to check the key and `\bibliography`

#### Scenario: Unknown to the explainer
- **WHEN** a message matches nothing known
- **THEN** no explanation is shown and the raw message stays

### Requirement: Fixes are offered only when safe
The system SHALL attach a one-click fix to an explanation only when the fix is certain: add `\usepackage{...}` for a command or environment a known package provides, open the setup for a missing compiler, install the one missing `.sty` package, update LaTeX packages for a package that is too old, or add `[fragile]` to a Beamer frame with verbatim code.

#### Scenario: Command from a package
- **WHEN** a build stops at `\toprule` and `booktabs` is not loaded
- **THEN** the explanation offers "Add \usepackage{booktabs}"

#### Scenario: Missing style file
- **WHEN** LaTeX cannot find `foo.sty` and no known package name is close
- **THEN** the explanation offers to install the package that has that file

#### Scenario: Missing slide theme
- **WHEN** LaTeX cannot find `beamerthemeX.sty`
- **THEN** the explanation names the theme, mentions adding a shared TeX folder for own themes, and offers to install it

### Requirement: Positions the compiler left out are filled in
The system SHALL find a position for a diagnostic that has none, by searching the source, so it can be marked in the editor. For a Unicode character LaTeX cannot print, it SHALL point at the first use outside a comment, also in a `.bib` file when the character is there.

#### Scenario: Unicode in a bibliography
- **WHEN** TeX reports an unsupported character read while printing the bibliography
- **THEN** the diagnostic points at the character in the `.bib` entry

### Requirement: Bibliography problems point at their entries
When latexmk reports failure only because of the bibliography and the document itself compiled, the system SHALL list the problems from the `.blg` file of BibTeX or Biber as warnings located at the line of the entry or of the bibliography file, at most 50 of them, and SHALL read the `.blg` only if the current build wrote it.

#### Scenario: Missing field
- **WHEN** BibTeX warns of a missing field in one entry and the PDF was made
- **THEN** a warning points at that entry's line in the `.bib` file and the build counts as successful

#### Scenario: Old log
- **WHEN** the `.blg` is older than the current build
- **THEN** its problems are not reported

### Requirement: Slide overflow and fragile frames are named
The system SHALL report a Beamer frame whose content does not fit as one warning on the frame's first line, and SHALL refuse to start TeX on a frame that shows verbatim code without `[fragile]`, naming the frame instead, with the last good PDF kept.

#### Scenario: Code on a slide
- **WHEN** a frame contains `lstlisting` and has no `[fragile]` option
- **THEN** the build ends at once with the fragile error before TeX runs

#### Scenario: Too full slide
- **WHEN** a frame's content is cut off
- **THEN** one warning "The slide is too full" appears on the frame's first line, once for all its overlays
