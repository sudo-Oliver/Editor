# collab-roles-sync Specification

## Purpose
Live editing of a project by several people without a server: invite codes per role, admission, what each role may do, and how the host protects the text from guests who do more than their role allows.

## Requirements

### Requirement: Each role has its own invite code
The system SHALL give the host one invite code per role (Editor, Reviewer, Reader), each holding the host's identity and a random 16-byte secret. A guest's role SHALL be the role of the code they used. Codes SHALL be accepted with any case and with spaces or dashes, and a code that is not valid SHALL be refused with "This is not a valid invite code".

#### Scenario: Pasted code with dashes
- **WHEN** a guest pastes a code with dashes, spaces and capital letters
- **THEN** it decodes to the same invitation

#### Scenario: Wrong secret
- **WHEN** a guest connects with a secret that matches none of the host's three
- **THEN** the host answers Denied and the guest does not join

### Requirement: Secrets and bans are enforced by the host
The system SHALL compare secrets in constant time, SHALL send away an endpoint the host banned for the rest of the session even if it presents a valid code, and SHALL let a guest the host already admitted reconnect without asking again, with the role it had.

#### Scenario: Banned guest returns
- **WHEN** a banned guest connects again with a valid code
- **THEN** it is denied

#### Scenario: Link breaks and heals
- **WHEN** a guest's connection drops and it reconnects
- **THEN** it keeps its role and what it typed meanwhile reaches the host

### Requirement: Joining on the local network needs the host's yes
The system SHALL, for a session visible on the local network, let a guest ask without a code, and the host SHALL decide on each request. A session not made visible SHALL deny guests without a code.

#### Scenario: Request without code
- **WHEN** a guest from the local network asks to join
- **THEN** the host sees "<name> asks to join the session" and the guest gets the role the host picks, or is denied

### Requirement: Readers cannot change the text
The system SHALL ignore every text update from a Reader, SHALL set a joined Reader's documents read-only, and SHALL let a Reader add or resolve comments only through the host, which applies them under the Reader's name and colour.

#### Scenario: Reader sends an update
- **WHEN** a Reader sends an update that adds a file
- **THEN** the host's project is unchanged and no other guest receives it

#### Scenario: Reader comments
- **WHEN** a Reader sends a comment on lines of `main.tex`
- **THEN** the host adds the comment with the Reader's name and everyone sees it

### Requirement: Reviewers may only suggest
The system SHALL check each update from a Reviewer on a copy of the shared text: the text outside suggested insertions and the set of files must stay as they were. An update that breaks this SHALL not be passed on to the host's editor or other guests, and the reviewer SHALL be banned for the session with a warning naming them and the reason. A Reviewer's own edits in the editor SHALL always be tracked as suggestions.

#### Scenario: Reviewer types a suggestion
- **WHEN** a Reviewer types text
- **THEN** it arrives as a suggestion and the shared text outside suggestions is unchanged

#### Scenario: Reviewer edits directly
- **WHEN** a Reviewer sends an update that changes text outside suggestions
- **THEN** the host emits a warning "<name> was removed from the session: ..." and bans them

#### Scenario: Reviewer turns tracking off
- **WHEN** a Reviewer tries to toggle track changes
- **THEN** the status says their role makes every edit a suggestion

### Requirement: The host cannot roll back a violating update
The system SHALL accept that a CRDT cannot undo an update once applied: a banned reviewer's update stays in the host's copy of the shared state even though it is not shown or forwarded. This limit is documented and not hidden.

#### Scenario: After a ban
- **WHEN** a reviewer is banned for an update outside suggestions
- **THEN** the offender is removed, and the host is told through a warning

### Requirement: Presence cannot be forged
The system SHALL let the host set the name, colour and role of every presence it relays, so that a guest cannot claim another person's identity or a higher role.

#### Scenario: Guest claims to be the host
- **WHEN** a guest sends a presence with another name and role
- **THEN** the others see the guest's own admitted name, colour and role

### Requirement: Paths and sizes from others are bounded
The system SHALL refuse a shared path that is empty, absolute or contains a parent or current-directory part, never write a joined project into an existing folder (it adds " 2", " 3" and so on), and keep hidden folders and unlisted file types out of what a host shares. Text files SHALL be at most 4 MiB each and 12 MiB in all, pictures and PDFs at most 8 MiB each and 48 MiB in all; larger files SHALL be left out and listed as skipped. A frame larger than 64 MiB SHALL be refused.

#### Scenario: Evil path
- **WHEN** a guest's project holds `../secret.tex` or `/etc/passwd`
- **THEN** the file is not written

#### Scenario: Joining into an existing name
- **WHEN** the folder "Paper" exists and a project named "Paper" is joined
- **THEN** it lands in "Paper 2"

#### Scenario: Hidden files stay home
- **WHEN** the host shares a project with `.editor/notes.txt`
- **THEN** that file is not part of the shared project

### Requirement: A session ends cleanly
The system SHALL tell guests "The host ended the session" when the host leaves, end the session when the project cannot be sent because it is too large, and leave any running session when another project is opened.

#### Scenario: Host quits
- **WHEN** the host closes the session
- **THEN** guests are told it ended and their session closes

#### Scenario: Open a different project
- **WHEN** the user opens a project other than the shared one
- **THEN** the session is left first
