# build-output-folder Specification

## Purpose
Where build files go, how stale or broken state is cleared, and how a failed build keeps the last good PDF.

## Requirements

### Requirement: Output goes to a hidden build folder
The system SHALL write build output to a `.build` folder: in the main file's folder for LaTeX, Tectonic, Pandoc and Slidev, and in the project root for Typst. The PDF is named after the main file.

#### Scenario: LaTeX build
- **WHEN** `paper.tex` builds
- **THEN** the PDF is `.build/paper.pdf` beside `paper.tex`, and no auxiliary files appear beside the source

#### Scenario: Typst build
- **WHEN** `main.typ` in the project root builds
- **THEN** the PDF is `.build/main.pdf` in the project root

### Requirement: The build folder stays out of the way
The system SHALL keep the build folder out of Time Machine and Spotlight on macOS, and the file tree and git panel SHALL not show or watch it.

#### Scenario: First build on a Mac
- **WHEN** the build folder is created
- **THEN** it is marked excluded from backups and indexing once, and later builds only check that mark

### Requirement: Output of vanished main files is removed
The system SHALL remove the PDF, SyncTeX and LaTeX state files of a main file that no longer exists, such as after a rename, and SHALL touch nothing else. A file goes only when it is named after a main file with a known source ending and no source of that name remains in the project. If the search for sources has to stop early, nothing is removed.

#### Scenario: Renamed main file
- **WHEN** `old.tex` is renamed to `new.tex` and `new.tex` builds
- **THEN** `.build/old.pdf` and the other `old.*` outputs are removed

#### Scenario: Output of another existing main file
- **WHEN** `.build/other.pdf` exists and `other.tex` is in the project
- **THEN** it stays

#### Scenario: Hidden or unrelated files
- **WHEN** `.build` holds files that are not outputs of a main file
- **THEN** they stay

### Requirement: Broken LaTeX state heals itself
The system SHALL recover when an earlier stopped or failed run left broken auxiliary files, by deleting LaTeX's state files and running once more, without the user doing anything. The PDF is not deleted by this.

#### Scenario: Corrupt aux file
- **WHEN** a build fails with an error in a file under `.build` or at `\begin{document}` or `\end{document}`
- **THEN** the state files are removed and the build repeats once, and a correct document then compiles

### Requirement: Rebuild from scratch on request
The system SHALL delete LaTeX's state and cached formats only when the author asks for a clean build, or when the author recompiles by hand after a failure with no unsaved change.

#### Scenario: Recompile from scratch
- **WHEN** the user chooses to recompile from scratch
- **THEN** state files and formats are removed first and the build runs fully

#### Scenario: Retry after installing a package
- **WHEN** the last build failed, nothing is unsaved, and the user clicks Recompile
- **THEN** the build starts from scratch, so an old failure is not repeated

### Requirement: A failed build keeps a usable PDF
The system SHALL offer a fresh PDF of a failed LaTeX run if one was written during that run, and otherwise SHALL report the earlier PDF as the last good one. A failed build SHALL NOT delete the PDF on screen of the same document.

#### Scenario: Error in the middle of a document
- **WHEN** LaTeX fails but still writes a PDF
- **THEN** the PDF is shown marked incomplete, with the errors listed

#### Scenario: Error before any output
- **WHEN** a build fails and writes no new PDF, and an earlier PDF exists
- **THEN** the earlier PDF stays and is marked as the last good one

### Requirement: Formats speed up repeated preambles safely
The system SHALL build a precompiled preamble for pdfLaTeX only after the same preamble has been used repeatedly, SHALL use it only for a full build, and SHALL drop it for one normal run when a build with it fails.

#### Scenario: Error with a format
- **WHEN** a build using a format fails
- **THEN** one build without the format decides whether the error is real, and the errors shown are the real ones

#### Scenario: Another engine
- **WHEN** the engine is LuaLaTeX or Tectonic, or the build is clean
- **THEN** existing formats are removed and not used
