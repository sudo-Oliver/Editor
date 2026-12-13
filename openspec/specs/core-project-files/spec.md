# core-project-files Specification

## Purpose
Files, folders and projects: the file tree, tabs, the projects hub and templates, and the outline. File operations must never overwrite or lose a user's work.

## Requirements

### Requirement: File tree operations stay inside the folder
The system SHALL create, rename, copy and move entries only inside the chosen folder and never replace an existing entry.

#### Scenario: Rename onto an existing name
- **WHEN** the user renames a file to a name that exists
- **THEN** the rename fails with "<name> already exists." and both files stay

#### Scenario: Name that leaves the folder
- **WHEN** a new name is empty, `.`, absolute or contains `..`
- **THEN** it is refused; a name with a subfolder such as `parts/a.tex` creates the folder

#### Scenario: Case-only rename
- **WHEN** the user renames `intro.tex` to `Intro.tex`
- **THEN** the rename works

#### Scenario: Creating or copying onto existing files
- **WHEN** the target exists
- **THEN** its content is kept; a copy gets a counted name such as "copy 2", also for files without an extension

#### Scenario: Open files in a moved folder
- **WHEN** a folder with open documents is moved or renamed
- **THEN** the paths of those documents follow it

#### Scenario: Order
- **WHEN** the tree is shown
- **THEN** folders come first, and the children of a collapsed folder are hidden

### Requirement: Deleting goes to the Trash
The system SHALL move deleted entries to the Trash or Recycle Bin after a confirmation.

#### Scenario: Confirm
- **WHEN** the user deletes an entry
- **THEN** a prompt says it can be put back from the Trash or Recycle Bin, and Cancel changes nothing

#### Scenario: Text file history
- **WHEN** the entry is a text file of up to 8 MB
- **THEN** its content is first kept in the file's earlier versions so that emptying the Trash does not lose it

#### Scenario: Project root
- **WHEN** the entry is the project folder itself
- **THEN** nothing happens

#### Scenario: Failure
- **WHEN** the move fails
- **THEN** the status line says the file cannot be moved and shows the reason

### Requirement: Tabs
The system SHALL show open documents, images and the PDF as tabs and keep the keyboard focus sensible when one closes.

#### Scenario: Close the active tab
- **WHEN** the active tab closes
- **THEN** the neighbouring tab becomes active, and with none left an image tab is shown, or in Vim mode the tree takes focus

#### Scenario: Close another tab
- **WHEN** a tab other than the shown one closes
- **THEN** the shown tab stays as it is

#### Scenario: Tabs hidden
- **WHEN** show-tabs is off in the settings
- **THEN** the tab bar is not shown

### Requirement: Projects hub
The system SHALL list known projects, most recently used first, and store the list in the user's config folder.

#### Scenario: Open
- **WHEN** a project is opened again
- **THEN** it moves to the top of the list without a duplicate

#### Scenario: Broken list
- **WHEN** the project list is missing or is not valid JSON
- **THEN** the hub shows an empty list and the app starts

#### Scenario: Rename and remove
- **WHEN** the user renames or removes a project in the hub
- **THEN** only the list changes, never the files

#### Scenario: Filter
- **WHEN** the user types a filter
- **THEN** title matches rank first and, with no filter, the order is kept

#### Scenario: Opening a file
- **WHEN** a file is opened from outside the editor
- **THEN** the project it belongs to is found

### Requirement: New projects and templates
The system SHALL create projects from templates without overwriting existing work.

#### Scenario: Name and folder
- **WHEN** the user names a project with an empty name or a slash, or picks a folder that already has files
- **THEN** it is refused; an empty existing folder is accepted

#### Scenario: Copying
- **WHEN** a project is copied or saved as a template
- **THEN** build output, `.git` and template metadata are left out, large projects and large files are refused or skipped, and a failed copy leaves no half template

#### Scenario: Decks
- **WHEN** a slide template is opened
- **THEN** it opens as a deck, and paper templates never do

#### Scenario: Gitignore
- **WHEN** a project gets a build folder
- **THEN** the `.gitignore` names it exactly once

### Requirement: Outline
The system SHALL show a heading tree of the document, built from its parse tree.

#### Scenario: Levels
- **WHEN** headings nest
- **THEN** they form a tree numbered by depth, starred sections have no number and empty titles are left out

#### Scenario: Collapse
- **WHEN** the user collapses a heading
- **THEN** only its subtree hides, and the state survives edits

#### Scenario: Figures and tables
- **WHEN** a section holds figures or tables
- **THEN** they hang below it and are counted apart

#### Scenario: Includes
- **WHEN** the document includes files
- **THEN** their headings appear in reading order and a cycle of includes ends

#### Scenario: Slides
- **WHEN** the document is a deck
- **THEN** slides appear under their section, named by title or by their first words if untitled
