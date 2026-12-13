# build-package-hints Specification

## Purpose
Hints in LaTeX projects for packages that are missing or unused, which stay silent unless they are sure.

## Requirements

### Requirement: Missing packages are marked where they are used
The system SHALL mark the first use of a command or environment that belongs to a known package when no loaded package or class provides it, with the message "<item> needs <package>, which is not loaded" and a fix that adds the package.

#### Scenario: booktabs not loaded
- **WHEN** any project file uses `\toprule` and nothing loads `booktabs`
- **THEN** the first use is marked and the fix adds `\usepackage{booktabs}` to the main file

#### Scenario: Provided by another package
- **WHEN** a loaded package also provides the command
- **THEN** no hint appears

### Requirement: Unused packages are marked at their load line
The system SHALL mark `\usepackage` of a package that has a known complete list of commands and none of them is used anywhere in the project, with the message "<package> seems unused" and a fix that removes it. Packages whose loading has an effect by itself SHALL never be marked.

#### Scenario: Unused package
- **WHEN** the project loads a checkable package and uses none of its commands or environments in any file
- **THEN** the load line is marked

#### Scenario: Use in another file
- **WHEN** a package's command is used only in an included chapter
- **THEN** the package is not marked unused

### Requirement: Silent when not sure
The system SHALL give no missing-package hint when the class or any loaded package is unknown, or the project has its own `.sty` or `.cls` files, or the command is defined by the project itself. It SHALL give no unused-package hint when the project has its own style files.

#### Scenario: Unknown class
- **WHEN** the document class is not one the editor knows
- **THEN** no missing-package hint appears

#### Scenario: Own style file
- **WHEN** the project contains a local `.sty`
- **THEN** no package is marked unused

### Requirement: Add needs a preamble
The system SHALL offer to add a package only when the main file has a document class, because a new package needs a preamble to go to.

#### Scenario: Main without preamble
- **WHEN** the main file has no `\documentclass`
- **THEN** missing packages get no add hint

### Requirement: Hints cover the whole project and only LaTeX
The system SHALL look at every LaTeX file of the project, away from the main thread, after each build, drop a result when a document changed meanwhile, and SHALL clear hints for Typst and Markdown main files.

#### Scenario: Typst project
- **WHEN** the main file is Typst
- **THEN** no package hints are shown

### Requirement: Slide code hints
The system SHALL mark frames of a Beamer project that show verbatim code without `[fragile]`, at the frame start and at the code, with a fix that adds `[fragile]`.

#### Scenario: Fix click
- **WHEN** the user uses the fragile fix
- **THEN** `[fragile]` is added to that frame's options
