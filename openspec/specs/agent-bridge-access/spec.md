# agent-bridge-access Specification

## Purpose
How AI tools on the same computer reach the editor through the agent bridge: the opt-in setting, the port, the token, and which files an agent can touch. The bridge is off by default and reaches nothing until the user turns it on.

## Requirements

### Requirement: The bridge is off by default
The system SHALL ship with the setting "Let AI tools work on this project" (`agent_bridge`) turned off, and a settings file without the key SHALL load as off.

#### Scenario: Fresh install
- **WHEN** the editor starts with no settings file
- **THEN** `agent_bridge` is false and no `automation.json` exists in the data folder

#### Scenario: Old settings file
- **WHEN** a settings file from an earlier version has no `agent_bridge` key
- **THEN** the bridge stays off

### Requirement: Nothing is reachable while the setting is off
The system SHALL NOT write `automation.json` and SHALL NOT start listening while the setting is off. When the setting is turned off after it was on, the system SHALL delete `automation.json` and answer every further command on an open connection with an error saying it is turned off in Settings.

#### Scenario: Turning the setting off
- **WHEN** the user turns the setting off while an agent is connected
- **THEN** `automation.json` is removed and the agent's next command gets the error "Turned off in the editor's Settings." and the connection closes

#### Scenario: Turning the setting on
- **WHEN** the user turns the setting on
- **THEN** the editor listens on 127.0.0.1 at a port it picks and writes `automation.json` with port, token and process id

### Requirement: The port is local and the connection file is private
The system SHALL listen on 127.0.0.1 only, and SHALL write `automation.json` readable by the current user only (mode 0600 on Unix). The file SHALL be removed when the editor quits.

#### Scenario: Other users of the computer
- **WHEN** another user of the computer looks for the port
- **THEN** they cannot read `automation.json` and so do not learn the token

### Requirement: A token authenticates every connection
The system SHALL generate a random token of 128 bits (32 hex characters) and SHALL require it as the first line of every connection. A wrong token SHALL be answered with "wrong token" after a delay of 500 ms and the connection SHALL be closed. Tokens SHALL be compared without exiting at the first differing byte.

#### Scenario: Wrong token
- **WHEN** a client sends a token that differs from the editor's
- **THEN** it gets `{"error":"wrong token"}` after about half a second and no command is run

#### Scenario: Right token
- **WHEN** a client sends the token, then one JSON command per line
- **THEN** each command gets exactly one JSON line back, `{"ok":...}` or `{"error":...}`

### Requirement: Malformed or oversized input is refused
The system SHALL answer a line that is not JSON with an error and keep the connection, and SHALL not accept a line longer than 4 MiB.

#### Scenario: Not JSON
- **WHEN** an authenticated client sends `hello`
- **THEN** it gets an error starting "not JSON" and may send the next command

### Requirement: Agents reach only text files inside the project
The system SHALL let an agent address only files that lie inside the open project, have the extension tex, latex, typ, md, markdown, bib, sty, cls or bst, and have no path part starting with a dot. Absolute paths outside the project, `..` parts, hidden folders (such as `.git` or `.editor`) and symbolic links that lead out of the project SHALL be refused with an error.

#### Scenario: Path outside the project
- **WHEN** an agent reads `file:/etc/passwd` or `file:../secret.tex`
- **THEN** the answer is an error that the file is not in the project, and nothing is read

#### Scenario: Hidden folder
- **WHEN** an agent reads `file:.git/config` or `lines:.editor/review.json:1-5`
- **THEN** the answer is an error that it is not a file the agent may reach

#### Scenario: Other file types
- **WHEN** an agent reads `file:figure.pdf`
- **THEN** the answer is an error that it is not a text file of the project

#### Scenario: Symbolic link out of the project
- **WHEN** a `.tex` file in the project is a link to a file outside it
- **THEN** the agent is refused

### Requirement: Release builds do not type or click for agents
The system SHALL offer typing, key presses, actions, clicks, screenshots, whole-buffer state and opening arbitrary paths only in builds with the cargo feature `automation`, which no release has. In other builds those commands SHALL answer that a build with the feature is needed.

#### Scenario: Typing in a release build
- **WHEN** an agent sends a `type` or `click` command to a release build
- **THEN** it gets an error that typing, clicking and screenshots need a build with the feature `automation`

#### Scenario: Open any path
- **WHEN** an agent sends `open` with a path to a release build
- **THEN** it gets "unknown command" and nothing is opened

### Requirement: Safe project actions are a short fixed list
The system SHALL accept only `save_all`, `git_checkpoint` and `refresh_citations` as project actions from an agent, and SHALL refuse any other name with an error that lists the allowed ones. A checkpoint SHALL save all files, stage every change and commit it with the given message, and SHALL never push.

#### Scenario: Forbidden action
- **WHEN** an agent asks for the project action `push` or `delete`
- **THEN** it gets an error "`push` is not allowed; allowed: save_all, git_checkpoint, refresh_citations."

#### Scenario: Checkpoint without a message
- **WHEN** an agent asks for `git_checkpoint` with an empty message
- **THEN** it gets an error that the message is missing and nothing is committed
