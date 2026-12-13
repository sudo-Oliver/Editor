# core-saving Specification

## Purpose
How the editor writes documents to disk without losing text: whole-file replacement, conflict detection, encoding safety and a version history outside the project.

## Requirements

### Requirement: Whole-file replacement
The system SHALL write a file by creating a temporary file in the same folder, syncing it and renaming it over the target, so that a crash or a full disk leaves the old file whole.

#### Scenario: Write fails
- **WHEN** a write cannot complete
- **THEN** the old file keeps its previous content and no cut-off file replaces it

#### Scenario: Links and rights
- **WHEN** the target is a symbolic link or has special permissions
- **THEN** the file behind the link changes, the link stays a link, and the new file keeps the rights of the one it replaces

#### Scenario: Read-only file
- **WHEN** the target is read-only
- **THEN** the save fails with a permission error and the file is not replaced

#### Scenario: Stale temporary files
- **WHEN** a folder holds temporary files of a crashed write that are at least one hour old and match the exact name pattern
- **THEN** the sweep removes them and leaves every other file alone

### Requirement: Saving detects changes by other programs
The system SHALL refuse to overwrite a file whose content on disk differs both from what the editor last read or wrote and from the text being saved, and SHALL ask the user to decide.

#### Scenario: File changed on disk
- **WHEN** another program changed the file after the editor opened or saved it and the user saves
- **THEN** the editor asks with the choices Keep my version, Load from disk, Save a copy and Cancel, and nothing is written until the user chooses

#### Scenario: Load from disk keeps local text recoverable
- **WHEN** the user chooses Load from disk while the document has unsaved edits
- **THEN** the unsaved text is kept in the file's history before it is replaced

#### Scenario: Disk already holds the same text
- **WHEN** the file on disk equals the text being saved
- **THEN** the save proceeds without a conflict

#### Scenario: Several documents with one conflict
- **WHEN** save-all meets a conflicting document
- **THEN** the other documents are still saved, the conflicting one stays unsaved with a status message, and the save-all reports failure so a build does not start

### Requirement: Encoding is preserved
The system SHALL read a file as UTF-8 when valid and otherwise as Windows-1252, and SHALL write it back in the encoding it was read in.

#### Scenario: Latin-1 file
- **WHEN** an older file with umlauts in Latin-1 or Windows-1252 is opened and saved
- **THEN** the bytes written use the same single-byte encoding and every byte value survives the round trip

#### Scenario: Character the encoding lacks
- **WHEN** the text contains a character the file's encoding cannot represent
- **THEN** the save fails naming that character and offering File > Convert to UTF-8, and no stand-in character is written

#### Scenario: Convert to UTF-8
- **WHEN** the user converts a file to UTF-8
- **THEN** a single-byte `inputenc` option in the preamble becomes `utf8`, the document counts as unsaved, and the next save rewrites it as UTF-8

#### Scenario: Binary or huge file
- **WHEN** a file contains a NUL byte or is larger than 64 MB
- **THEN** the editor refuses to open it as text and says why

### Requirement: Earlier versions
The system SHALL keep the previous content of a file outside the project before a save, a reload after an outside change, a disk-over-local choice or a move to the Trash replaces it.

#### Scenario: Save replaces content
- **WHEN** a save changes the file's bytes
- **THEN** the old bytes are added to the file's history, compressed, newest first

#### Scenario: History thins out
- **WHEN** versions age
- **THEN** they thin to one per minute for the last hour, one per hour for the last day and one per day for a month, the newest three and ten overall are always kept, and the history stays within its per-file and total size limits

#### Scenario: History failure
- **WHEN** keeping a version fails
- **THEN** the save itself still goes ahead

### Requirement: Quit and close never drop unsaved text
The system SHALL save every open document with a path when the app quits or the window closes, and SHALL ask when a single tab is closed with a conflict.

#### Scenario: Quit
- **WHEN** the user quits with unsaved documents
- **THEN** they are saved first, and documents that could not be saved keep their recovery copy

#### Scenario: Window close blocked
- **WHEN** a document cannot be saved on window close
- **THEN** the window stays open

#### Scenario: Close a tab
- **WHEN** the user closes a tab and the save fails
- **THEN** the tab stays open and the status line shows the error
