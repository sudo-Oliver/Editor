# build-trigger Specification

## Purpose
When builds start by themselves, how they queue, and how the editor behaves while a compiler is still being installed.

## Requirements

### Requirement: Compile on save by default
The system SHALL start a build after a successful save when the trigger is `save`, which is the default. Saving SHALL write unsaved documents before a build begins.

#### Scenario: Save
- **WHEN** the user saves a document in a project with the default trigger
- **THEN** a build starts

#### Scenario: Recompile by hand
- **WHEN** the user asks to recompile with unsaved documents
- **THEN** they are saved first, and the build does not start if saving fails

### Requirement: Compile while typing is opt-in
The system SHALL start builds after a pause in typing, 300 milliseconds by default (`debounce_ms`), only when the trigger is `type`. A trigger in `.editor.toml` SHALL win over the user's own setting for all projects.

#### Scenario: Setting on
- **WHEN** the user turned on compile while typing and `.editor.toml` names no trigger
- **THEN** a pause in typing starts a build

#### Scenario: Project says save
- **WHEN** `.editor.toml` says `trigger = "save"`
- **THEN** typing does not start builds even if the user's setting is on

### Requirement: Typing does not interrupt a running build
The system SHALL NOT cancel a running build for an automatic trigger. It SHALL remember that another build is wanted and run it once the current build ends. A build the author asks for by hand SHALL replace the running one.

#### Scenario: Pause while compiling
- **WHEN** a build is running and the typing pause ends
- **THEN** the running build continues and one more build follows it

### Requirement: Builds wait for a compiler that is being installed
The system SHALL NOT start a build with a compiler whose install is still running. It SHALL say that the language is still being set up and that the PDF follows on its own, and SHALL recompile when the install finishes if the last build did not succeed.

#### Scenario: MacTeX is downloading
- **WHEN** the user compiles a LaTeX file while the complete TeX is still installing and no working LaTeX exists
- **THEN** the status says LaTeX is still being set up, with a percentage while it downloads

#### Scenario: Install finishes
- **WHEN** a compiler finishes installing and the last build failed
- **THEN** the document compiles again

### Requirement: Markdown to PDF needs Pandoc
The system SHALL say that a PDF from Markdown needs Pandoc, with its size, and point to Settings under Writing tools, when Pandoc is not installed and not being installed.

#### Scenario: Plain Markdown
- **WHEN** a Markdown file is compiled and Pandoc is missing
- **THEN** no build runs and the status explains how to install Pandoc

### Requirement: A project folder is needed
The system SHALL say "Open a folder first." when asked to build without an open project.

#### Scenario: No folder
- **WHEN** Recompile is used with no folder open
- **THEN** the status says to open a folder first
