# core-app-shell Specification

## Purpose
The app around the editor: updates, single instance and file hand-over, Windows title bar, the `editor` terminal command and problem reports to GitHub.

## Requirements

### Requirement: Safe updates
The system SHALL update itself only from a published GitHub release that has an installer with a checksum, and only when it runs from an installed app.

#### Scenario: Release without checksum
- **WHEN** the newest release lacks the platform installer or its sha256 digest
- **THEN** it is not offered, and drafts and prereleases are ignored

#### Scenario: Version order
- **WHEN** versions are compared
- **THEN** each dotted part is compared as a number, so 0.10.0 is newer than 0.9.0

#### Scenario: Development build
- **WHEN** the app runs from cargo or outside the install location
- **THEN** it never asks for updates

#### Scenario: Frequency
- **WHEN** the app runs
- **THEN** it checks about ten seconds after start and then every six hours, with no account and no data sent

#### Scenario: Homebrew
- **WHEN** the app was installed with the Homebrew cask
- **THEN** the update goes through Homebrew

#### Scenario: Unsaved text
- **WHEN** the user applies an update
- **THEN** unsaved text is saved first, as on every quit

### Requirement: Single instance on Windows
The system SHALL run one editor per user on Windows and hand files from a second start to the first.

#### Scenario: Second start
- **WHEN** a file is opened from Explorer while the editor runs
- **THEN** the second start passes the path over a user-specific named pipe, allows the first process to take the foreground and exits

#### Scenario: Busy first editor
- **WHEN** the first editor is still starting
- **THEN** the second start waits up to five seconds for its pipe

#### Scenario: macOS
- **WHEN** the app runs on macOS
- **THEN** the system's open events do this and nothing is handed over by the app

### Requirement: Windows title bar
The system SHALL draw its own title bar on Windows with Windows' own window behavior.

#### Scenario: Caption buttons and drag
- **WHEN** the user rests on maximize, double-clicks the bar or drags to a screen edge
- **THEN** Snap Layouts, maximize and edge snapping work because the bar is a drag area and the buttons are Min, Max and Close areas

### Requirement: Terminal command
The system SHALL offer to install an `editor` command that links into the first folder on the shell path that accepts it.

#### Scenario: Folder works
- **WHEN** a folder on the path is writable
- **THEN** the link goes there

#### Scenario: No folder works
- **WHEN** none is writable
- **THEN** an administrator is needed and the user is told

### Requirement: Problem reports
The system SHALL turn a user's description into a prefilled GitHub issue of sudo-Oliver/Editor, never an email and never sent without the user pressing the button on GitHub.

#### Scenario: Content
- **WHEN** a report is made
- **THEN** the first line of the description is the title (or "Problem report" when empty) and the body adds the version, tools found, last build status and the last 40 log lines

#### Scenario: Privacy
- **WHEN** details contain the home folder, in any letter case
- **THEN** it is shown as `~`

#### Scenario: Long reports
- **WHEN** the address would exceed 7000 characters
- **THEN** the details are shortened to fit, the full text goes to the clipboard and the body says so

#### Scenario: Crash
- **WHEN** the last run crashed
- **THEN** its recorded text is offered in the report once
