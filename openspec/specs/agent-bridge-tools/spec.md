# agent-bridge-tools Specification

## Purpose
The read and build tools an AI agent gets from `tools/editor-mcp` and the editor, and how they answer: terse plain text with addresses, bounded in size, counting unsaved text.

## Requirements

### Requirement: The MCP server exposes a fixed tool list
The MCP server `editor-mcp` SHALL speak MCP over stdio and send working rules at the handshake. It SHALL offer the project tools workspace_map, read_unit, cite_search, find_text, context_pack, verify, patch_unit, agent_log, source_info, source_search, check_claims, similarity_check, review_list, review_context, paper_audit, build_diagnostics, build_and_diagnose, pdf_inspect, ui_navigate and project_action. Development tools SHALL work only against a build with the feature `automation`. An unknown tool name SHALL be an error.

#### Scenario: Unknown tool
- **WHEN** an agent calls a tool that does not exist
- **THEN** the answer is an error "unknown tool <name>"

#### Scenario: Editor not running
- **WHEN** no `automation.json` exists because the editor is off or the setting is off
- **THEN** the tool answers an error that no editor with automation runs

#### Scenario: Editor quit
- **WHEN** `automation.json` exists but nothing listens on the port
- **THEN** the tool says the editor does not answer and points to editor_log

### Requirement: The map shows the whole project in a screenful
The system SHALL answer `workspace_map` with each text file (main file first) as path, line count and word count, then its sections as `L<line> <level> <title>`, figures, tables, references and slides, then the bibliographies with entry counts and a build line with error and warning counts. With detail `files` it SHALL leave out the sections. Unsaved text SHALL count.

#### Scenario: Map with unsaved edits
- **WHEN** a buffer has unsaved text and an agent asks for the map
- **THEN** counts and sections come from the unsaved text

### Requirement: Units are read by address with a size limit
The system SHALL read `sec:`, `lines:`, `bib:`, `file:` and `preamble` addresses, and SHALL cut the answer at a line boundary at `max_chars` (12000 by default, between 200 and 200000) with a note of how much was cut and how to read the rest. A section SHALL run from its heading to the next heading of the same or a higher rank.

#### Scenario: Long section
- **WHEN** a section is longer than the limit
- **THEN** the text ends with "[cut at N of M chars; read lines: for the rest]"

#### Scenario: Unknown bib key
- **WHEN** an agent reads `bib:nokey`
- **THEN** the answer says there is no source with that key and that `cite_search` finds real keys

#### Scenario: Bad range
- **WHEN** an agent reads `lines:main.tex:0-3` or a range whose end precedes its start
- **THEN** the answer is an error that lines start at 1

### Requirement: Citation search offers only keys that exist
The system SHALL answer `cite_search` with lines `key | authors (year) | title` from the live bibliography index, at most 8 by default and 50 at most, and SHALL say so when nothing matches. While the bibliography is being read it SHALL answer that it is not ready.

#### Scenario: No hit
- **WHEN** a query matches nothing
- **THEN** the answer says none were found and how many sources the project has

### Requirement: Finding and context stay within a budget
The system SHALL answer `find_text` with the best matching sections (6 by default, 1 to 30), each with its address, line range and the matching line, and `context_pack` with matching sections in full and every other section as one line within a budget of `budget_chars` (8000 by default, 1000 to 100000), saying what did not fit.

#### Scenario: Nothing matches
- **WHEN** a query matches no section
- **THEN** the answer says nothing matches in N sections

### Requirement: Build diagnostics are one line each
The system SHALL answer `build_diagnostics` with `ERR file:line message` or `WARN file:line message` lines using only the first line of each message, "OK, no errors or warnings" when there are none, and "building" while a build runs. `build_and_diagnose` SHALL start a build, wait up to `wait_seconds` (60 by default, 1 to 300), and answer `OK (<ms>, <pages>p)` with warnings, or the error lines. If the build is still running at the limit it SHALL say so instead of waiting on.

#### Scenario: Build with an error
- **WHEN** a build fails
- **THEN** the answer lists `ERR file:line message` lines

#### Scenario: Slow build
- **WHEN** the build runs longer than `wait_seconds`
- **THEN** the answer says it is still building and to ask build_diagnostics later

#### Scenario: No project
- **WHEN** no project is open
- **THEN** the build tool answers "No project is open."

### Requirement: PDF inspection is bounded
The system SHALL answer `pdf_inspect` for a page of the last built PDF in the mode text, boxes or image, refuse other modes, refuse a page that does not exist with the page count, and refuse when no PDF has been built. Text SHALL be cut at `max_chars` (between 200 and 50000).

#### Scenario: Page out of range
- **WHEN** an agent asks for page 9 of a 3-page PDF
- **THEN** the answer says the PDF has 3 pages and page 9 does not exist

#### Scenario: No PDF
- **WHEN** nothing has been built
- **THEN** the answer says there is no built PDF yet

### Requirement: Navigation shows the person a place
The system SHALL, for `ui_navigate` with a `sec:`, `lines:` or `file:` address, open the file and put the cursor on the first line, and with `show_pdf` move the PDF there when SyncTeX is available, otherwise saying why not.

#### Scenario: Unknown kind
- **WHEN** an agent navigates to `bib:key`
- **THEN** the answer says it cannot go to `bib` and lists sec, lines and file

### Requirement: Isolated launch for tests
The development tool editor_launch SHALL by default start the editor with its own temporary home folder, so that the user's settings and data stay untouched.

#### Scenario: Default launch
- **WHEN** editor_launch runs without `isolated` set to false
- **THEN** settings and data go to a temporary folder

### Requirement: Development tools need a development build
The tools editor_launch, editor_quit, editor_log, editor_state, editor_type, editor_keys, editor_action, editor_actions, editor_click, editor_hover, editor_screenshot and editor_open SHALL answer an error against a build without the feature `automation`, so a released editor offers no typing, clicking or screenshots to an agent.

#### Scenario: Release build
- **WHEN** an agent calls editor_type against the released app
- **THEN** the answer is an error and nothing is typed

### Requirement: The handshake carries the working rules
The instructions sent at the handshake SHALL tell the agent to map first, read by address, cite only keys `cite_search` returns, take facts about sources only from the library tools, give a reason and sources with every edit, attribute only what `check_claims` marks SUPPORTED, run `similarity_check` on new paragraphs and `paper_audit` before declaring a section finished, answer feedback only by proposing edits, and reply tersely.

#### Scenario: Integrity rules at the handshake
- **WHEN** an agent connects
- **THEN** the instructions it receives name the library tools as the only source of facts about sources and require check_claims before attribution
