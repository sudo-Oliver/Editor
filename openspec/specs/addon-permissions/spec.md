# addon-permissions Specification

## Purpose
What an add-on (a separate program talking JSON lines with the editor) may ask of the editor: the manifest it must declare, the user's consent before it runs, the permission each request needs, and the limits on files, secrets, links and size. Add-ons are not sandboxed, so these checks limit the protocol and not the program.

## Requirements

### Requirement: A manifest is validated before an add-on is used
The system SHALL read `addon.toml` and refuse the add-on when the id is empty or has characters other than a-z, 0-9 and `-`, when `api` is outside the versions the editor runs (currently 1 to 2), when a command id has characters other than a-z, 0-9, `-` and `_`, when the program or icon path is empty, absolute or leads out of the add-on folder, or when the file has unknown keys. An add-on that needs a newer editor than the running one SHALL be reported as such.

#### Scenario: Program leads out
- **WHEN** the manifest names the program `../evil`
- **THEN** it is refused with "files must stay inside the add-on folder"

#### Scenario: Newer API
- **WHEN** the manifest asks for API 9
- **THEN** it is refused with a message naming the supported range

#### Scenario: Broken manifest
- **WHEN** `addon.toml` has a syntax error
- **THEN** the add-on is listed as an error and the others still load

### Requirement: An add-on is turned off until the user consents
The system SHALL start an installed add-on turned off and SHALL ask the user before the first time it is turned on, showing its permissions, even when it asks for none. The consent SHALL be kept per add-on; an update that asks for a permission not yet granted SHALL ask again.

#### Scenario: First turn-on
- **WHEN** the user turns on an add-on that was never granted
- **THEN** a consent dialog lists what it may do and the add-on starts only after the user confirms

#### Scenario: New permission
- **WHEN** an update adds the permission `secrets`
- **THEN** turning it on asks again

### Requirement: Every request is checked against a declared permission
The system SHALL map each request to one permission (read_project, edit_documents, compile, secrets or citations): reading and querying the project, PDF and git to read_project; changing, renaming, deleting files and proposing edits to edit_documents; compile, cancel and save to compile; keychain access to secrets; citations, bibliography entries, opening a PDF or a link to citations. A request whose permission the manifest did not list SHALL be answered with an error naming the permission and SHALL not reach the editor.

#### Scenario: Read without permission
- **WHEN** an add-on without `read_project` sends `ReadFile`
- **THEN** it gets "The add-on did not ask for the permission to: Read project files."

#### Scenario: Permission declared
- **WHEN** an add-on with `compile` sends `Compile`
- **THEN** the build starts and the reply tells whether it succeeded with its diagnostics

### Requirement: File requests stay inside the project
The system SHALL resolve every path from an add-on against the project and SHALL refuse absolute paths, `..` parts, anything inside `.git`, and links whose target lies outside the project (checking the deepest existing part of the path). A project must be open.

#### Scenario: Escape by symlink
- **WHEN** an add-on reads `link/secret.txt` and `link` points outside the project
- **THEN** it is refused as outside the project

#### Scenario: Git internals
- **WHEN** an add-on writes `.git/config`
- **THEN** it is refused with "belongs to Git"

#### Scenario: No project
- **WHEN** no project is open
- **THEN** file requests answer "No project is open."

### Requirement: Edits need one exact match
The system SHALL replace text for an edit request only when the old text occurs exactly once, and SHALL refuse an empty old text, text not found, and text occurring more than once with a message saying how many times.

#### Scenario: Ambiguous text
- **WHEN** the old text occurs three times
- **THEN** the edit is refused with "occurs 3 times. Include more around it." and nothing changes

#### Scenario: Not found
- **WHEN** the old text is absent
- **THEN** the edit is refused with "was not found"

### Requirement: Reads are size limited
The system SHALL refuse to read a project file larger than 8 MiB for an add-on and SHALL treat a message line from an add-on longer than 64 MiB as invalid without stopping the add-on, and keep a bounded queue so that an add-on that talks faster than the panel reads waits.

#### Scenario: Large file
- **WHEN** an add-on reads a 20 MiB file
- **THEN** it gets "too large to read"

#### Scenario: Garbage line
- **WHEN** an add-on prints a line that is not valid JSON
- **THEN** the editor reports an invalid message and keeps reading later lines

### Requirement: Proposed edits are reviewed by the person
The system SHALL show edits an add-on proposes as blocks in a read-only review (old lines red, new lines green) and change the document only block by block as the person accepts, one undo step each. The add-on SHALL hear the decisions after every block has one, a cancelled review SHALL answer an error, and a second review of the same file SHALL be refused while one is open. A proposal that changes nothing SHALL answer at once with nothing accepted or rejected.

#### Scenario: Accept some
- **WHEN** the person accepts block 1 and rejects block 2
- **THEN** the document contains only block 1's change and the add-on is told accepted [0], rejected [1]

#### Scenario: Add-on turned off during review
- **WHEN** the add-on is stopped while a review is open
- **THEN** the review ends

### Requirement: Deleting moves to the trash and protects unsaved work
The system SHALL move a file an add-on deletes to the system trash after keeping a copy of its text in the editor's history, SHALL refuse deleting the project itself, a missing path, or a path with unsaved changes in an open document, and SHALL close the documents of the deleted path.

#### Scenario: Unsaved changes
- **WHEN** an add-on deletes a file that is open with unsaved changes
- **THEN** it is refused with "has unsaved changes"

### Requirement: Secrets are kept per add-on in the keychain
The system SHALL store and read an add-on's secrets only in the system keychain under the add-on's own id, so that one add-on cannot read another's, and SHALL need the `secrets` permission. Uninstalling with data removed SHALL delete the secrets the add-on kept, found by a ledger of key names.

#### Scenario: Other add-on's key
- **WHEN** add-on `a` asks for the key that add-on `b` stored under the same name
- **THEN** it gets its own value or nothing, never `b`'s

#### Scenario: Uninstall with data
- **WHEN** the user removes an add-on and its data
- **THEN** its folder, data folder and keychain secrets are deleted

### Requirement: Add-ons may open https links and their own schemes only
The system SHALL open a link for an add-on only when its scheme is `https`, or is listed in its manifest's `url_schemes` and is not `file`, `javascript`, `data` or `http`, the link has something after the scheme, and it holds no control characters.

#### Scenario: Own scheme
- **WHEN** an add-on with `url_schemes = ["zotero"]` opens `zotero://select/library/items/ABCD`
- **THEN** the link opens

#### Scenario: Refused schemes
- **WHEN** an add-on opens `file:///etc/passwd`, `http://example.org` or `mailto:a@b.c`
- **THEN** it gets "The add-on may not open this link"

### Requirement: Activation starts an add-on only when needed
The system SHALL start an add-on at the moments its manifest lists (panel, project, command, citations, a file or folder in the project, a file name pattern, or a language), and opening its panel or running its command SHALL always start it. A `contains:` path SHALL not be absolute, hold `..` or a colon.

#### Scenario: File pattern
- **WHEN** an add-on activates on `file:*.bib` and a `refs.bib` opens
- **THEN** the add-on starts

#### Scenario: Bad activation
- **WHEN** a manifest says `contains:../x`
- **THEN** the manifest is refused with a message listing the valid activations

### Requirement: The add-on ends with the editor's request
The system SHALL end an add-on's program and the programs it started when it is turned off, uninstalled or the editor closes, even when it ignores a closed stdin.

#### Scenario: Add-on ignores stdin
- **WHEN** the editor drops the add-on
- **THEN** the program is stopped after a short grace period

### Requirement: Add-ons are absent when the feature is off
The system SHALL show no add-on panel, marketplace or "Cite from a DOI" command and start no add-on in a build without the cargo feature `addons`. (The default features of the current source tree include `addons`; the release plan documents that the first release ships without them.)

#### Scenario: Build without the feature
- **WHEN** the editor is built with `--no-default-features --features collab`
- **THEN** the Add-ons panel and DOI command are absent
