## MODIFIED Requirements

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

## ADDED Requirements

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
