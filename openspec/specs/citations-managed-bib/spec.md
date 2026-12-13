# citations-managed-bib Specification

## Purpose
A bibliography that a reference manager (such as Zotero, through an add-on) keeps in step stays editable: the user's corrections are never overwritten, what the user deleted does not come back, and no key changes.

## Requirements

### Requirement: Managed files are marked
The system SHALL treat a bibliography whose first line starts with `% editor:managed` (a leading byte order mark allowed) as kept by an add-on, and SHALL add nothing to it from the "add entry" path, also while the add-on is off.

#### Scenario: Marker only on the first line
- **WHEN** `% editor:managed` appears after the first line
- **THEN** the file is not managed

### Requirement: Each kept entry carries its source mark
The system SHALL write above each entry a line `% source: <id> <hash>`, with the id the manager knows the work by and a hash of the entry as last written.

#### Scenario: First sync
- **WHEN** two sources are synced into an empty file
- **THEN** the file starts with the managed line, each entry has a source mark, and the keys follow the key schema

### Requirement: Edits by hand stay byte for byte
The system SHALL update an entry only while its text still has the recorded hash. An entry whose text differs was edited by the user and SHALL stay exactly as it is, also when the source changes later; the report SHALL say it was kept.

#### Scenario: Edited title
- **WHEN** the user wraps `GPU` in braces in an entry and the source later changes that entry's title
- **THEN** the file keeps the user's text and the new title does not appear

### Requirement: Keys are stable
The system SHALL keep the key of an entry across syncs, also when the source's title changes, and SHALL NOT give a key that another file of the project uses.

#### Scenario: Source changes title
- **WHEN** the source title changes and the entry was not edited
- **THEN** the entry is updated in place under the same key

#### Scenario: Key used elsewhere
- **WHEN** the project's own bibliography already has `kim2020mine`
- **THEN** a new managed entry that would get that key gets `kim2020minea`

### Requirement: Nothing is written when nothing changed
The system SHALL leave the file unchanged, and report nothing, when a sync finds the same sources again.

#### Scenario: Second sync
- **WHEN** the same sources are synced again
- **THEN** the text is identical to the first result

### Requirement: What the user deleted stays out
The system SHALL remember the sources whose entries the user removed (with their mark) and not write them again, and SHALL keep the user's own entries and comments in the file.

#### Scenario: Deleted entry
- **WHEN** the user removes an entry with its mark and adds `@misc{own2021, ...}` by hand
- **THEN** the next sync does not bring the entry back, and the hand-made entry stays

### Requirement: Dropped sources leave unless cited
The system SHALL remove an entry from the file when its source is gone, unless a document cites its key; a cited entry SHALL stay and be marked as not in the source any more.

#### Scenario: Cited entry dropped
- **WHEN** a source disappears while its key is cited
- **THEN** the entry stays with a note, and when it is not cited it is removed

### Requirement: A computer whose manager has not synced yet changes nothing
The system SHALL NOT remove an entry for a source that the manager on this computer has never held (a project cloned before the manager synced), and SHALL report it as not in the source on this computer yet.

#### Scenario: Clone before sync
- **WHEN** a clone's manager holds none of the sources
- **THEN** the file stays as it is, with no entry removed

#### Scenario: Held then deleted
- **WHEN** this computer's manager held source A and now lacks it
- **THEN** the entry of A is removed

### Requirement: Works the project already has are not written twice
The system SHALL NOT write an entry for a work (same DOI, or same title and year) that another bibliography of the project holds, and SHALL report the key it has there. Two linked managed files SHALL never hold the same key or the same source: the one whose path sorts first keeps it, also when the index is stale.

#### Scenario: Own entry exists
- **WHEN** the project's `.bib` already has the work by DOI
- **THEN** the managed file gets no entry for it and the report names the existing key

#### Scenario: Two linked files
- **WHEN** two managed files would both take a source
- **THEN** only the file that sorts first holds it

### Requirement: Syncing refuses to overwrite a user's file
The system SHALL refuse to sync into a file that is not empty and is not managed ("a bibliography of your own"), into a file that is not `.bib`, and into a file with unsaved changes in the editor.

#### Scenario: Own file
- **WHEN** an add-on asks to sync into an existing unmarked `references.bib`
- **THEN** the sync fails with a message to choose another name, and the file is untouched

### Requirement: Convergence
The system SHALL give a file that says the same when synced again, never changes a key, keeps hand edits, keeps deleted entries out and keeps cited entries, after any sequence of source additions, changes and drops combined with user edits, deletions and citations.

#### Scenario: Long run
- **WHEN** hundreds of random changes happen on both sides
- **THEN** after each sync a further sync writes nothing and all of the above still holds
