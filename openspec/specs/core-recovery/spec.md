# core-recovery Specification

## Purpose
How unsaved text survives a crash, a deleted file or a killed process, and how crashes become problem reports.

## Requirements

### Requirement: Recovery copies of unsaved text
The system SHALL copy the text of every unsaved document with a path to a private folder in the user's data directory about one second after typing pauses, and SHALL do nothing while nobody types.

#### Scenario: Typing
- **WHEN** the user edits a document and pauses
- **THEN** a copy of the text is written atomically outside the project, so a crash loses at most a few seconds

#### Scenario: Copy is private
- **WHEN** the recovery folder is created on macOS
- **THEN** it and its files are readable only by the owner, and nothing is ever written into the project or a repository

#### Scenario: Typing during a copy
- **WHEN** the user types while a copy is being written
- **THEN** another copy is scheduled

#### Scenario: Saved text
- **WHEN** a document is saved or closed
- **THEN** its recovery copy is removed

### Requirement: Offer recovery after a crash
The system SHALL, when a project opens, offer to recover copies that a program that is no longer running left behind for that project.

#### Scenario: Copies left by a crash
- **WHEN** a project opens and copies exist for its files, written by a process that is gone, whose text differs from the file on disk
- **THEN** a prompt "Recover unsaved changes?" lists the file names with Recover, Discard and Decide later

#### Scenario: Copies of a running editor
- **WHEN** a copy belongs to an editor process that still runs
- **THEN** it is not offered

#### Scenario: Copy equals disk
- **WHEN** a copy has the same text as the file on disk
- **THEN** it is silently deleted

#### Scenario: Other project
- **WHEN** a copy is for a file outside the opened project
- **THEN** it is left in place for later

#### Scenario: Unfinished temp file
- **WHEN** a file in the recovery folder is an unfinished temp file
- **THEN** it is deleted without a prompt

#### Scenario: Unreadable copy
- **WHEN** a copy cannot be parsed, for example because a newer version wrote it
- **THEN** it is moved into an `unreadable` folder inside the recovery folder, never over an earlier one, and is never offered for recovery

#### Scenario: Recover
- **WHEN** the user chooses Recover
- **THEN** each file opens with its recovered text as unsaved edits, so undo shows the text on disk, and a missing file is created first

#### Scenario: Discard
- **WHEN** the user chooses Discard
- **THEN** the text goes into the file's earlier versions before the copy is removed

### Requirement: File removed by another program
The system SHALL keep the text of an open document whose file another program deleted or moved, and mark it unsaved.

#### Scenario: File vanishes
- **WHEN** the file of a clean open document disappears from disk
- **THEN** the text stays open, counts as unsaved, gets a recovery copy and the user is told

#### Scenario: Clean document changed outside
- **WHEN** another program changes a file whose document has no unsaved edits
- **THEN** the document reloads the new text, the old text goes into the history and undo can restore it

#### Scenario: Dirty document changed outside
- **WHEN** another program changes a file whose document has unsaved edits
- **THEN** the document is not reloaded

### Requirement: Crash report on next start
The system SHALL record a panic on the main thread with a backtrace and offer it in a problem report on the next start, once.

#### Scenario: Main thread panic
- **WHEN** the main thread panics
- **THEN** the version, message and backtrace are written to `last-crash.txt` in the data directory

#### Scenario: Worker panic
- **WHEN** a worker thread panics
- **THEN** no crash file is written because the app keeps running

#### Scenario: Next start
- **WHEN** the crash file is read for a report
- **THEN** it is deleted and cut to its first 80 lines
