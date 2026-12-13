# build-main-file Specification

## Purpose
How the editor decides which file to compile when a project has many, and how the user pins that choice.

## Requirements

### Requirement: A configured main file wins
The system SHALL compile the file named by `main` in `.editor.toml`, relative to the project, whatever file is active.

#### Scenario: Pinned main file
- **WHEN** `.editor.toml` says `main = "thesis/main.tex"` and the user edits a chapter
- **THEN** a build compiles `thesis/main.tex`

### Requirement: A LaTeX file compiles through its root
Without a configured main file, the system SHALL treat a file with a `\documentclass` line as a root. For another `.tex` file it SHALL use `main.tex` of the project if that is a root, else the first root `.tex` file in the project folder by name, else the active file itself.

#### Scenario: Active file is a root
- **WHEN** the active file contains `\documentclass`
- **THEN** it is the main file

#### Scenario: Active file is an included part
- **WHEN** the active file `sub/part.tex` has no `\documentclass` and `paper.tex` in the project folder has one
- **THEN** a build compiles `paper.tex`

### Requirement: Typst and Markdown main files
For Typst, the system SHALL use `main.typ` in the project when it exists, else the active file. For Markdown, the active file SHALL be the main file.

#### Scenario: Typst project with main.typ
- **WHEN** a project has `main.typ` and the user edits `chapter.typ`
- **THEN** the build compiles `main.typ`

#### Scenario: Folder of Markdown notes
- **WHEN** the user switches from `a.md` to `b.md`
- **THEN** the main file is the newly active file

### Requirement: Choosing the main file keeps other settings
The system SHALL write the user's choice of main file into `.editor.toml` and SHALL keep every other line of that file, including comments. Unknown keys in `.editor.toml` SHALL be rejected with an error naming the file.

#### Scenario: Setting main
- **WHEN** the user marks a file as main and `.editor.toml` already has comments and other keys
- **THEN** only the `main` line changes

#### Scenario: Typo in the settings file
- **WHEN** `.editor.toml` has a key the editor does not know
- **THEN** the status shows an error beginning `.editor.toml:` and the project uses its defaults

### Requirement: Extra TeX folders are optional and exact
The system SHALL pass the folders listed in `tex_folders` of `.editor.toml` to LaTeX as extra search places, relative to the project, and SHALL skip any that do not exist. On Windows the folders SHALL have no `\\?\` prefix.

#### Scenario: Shared theme folder
- **WHEN** a deck uses a theme that lives in a folder listed in `tex_folders`
- **THEN** the theme is found and the deck builds

#### Scenario: Folder is gone
- **WHEN** a listed folder does not exist
- **THEN** it is left out and the build still runs
