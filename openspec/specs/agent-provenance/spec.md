# agent-provenance Specification

## Purpose

TBD - created by archiving change agent-academic-integrity. Update Purpose after archive.

## Requirements

### Requirement: Every agent edit has a reason and sources
`patch_unit` SHALL refuse, with nothing changed, an edit without a `reason`. Every cite key in `sources` SHALL exist in the bibliography and every address in `sources` SHALL name an existing unit, or the edit is refused with nothing changed. An optional `answers` names the feedback the edit responds to.

#### Scenario: No reason
- **WHEN** the agent patches without a reason
- **THEN** the edit is refused and the answer asks for a reason

#### Scenario: Unknown source
- **WHEN** `sources` names a key that is not in the bibliography
- **THEN** the edit is refused with nothing changed

### Requirement: Every applied or proposed edit is logged in the project
Each applied or suggested edit SHALL append one line to `.editor/agent-log.jsonl` in the project, holding the time in UTC, the tool, the address, the mode, whether it was a suggestion, the reason, the sources, what it answers, the lines removed and added, a hash of the old and new text of the unit and short excerpts of both. A dry run SHALL NOT be logged. The log SHALL stay out of the file tree and travel with the project in git.

#### Scenario: Logged edit
- **WHEN** the agent applies an edit with reason and sources
- **THEN** one line with these fields is added to the log

#### Scenario: Dry run
- **WHEN** the agent patches with `dry_run`
- **THEN** nothing is changed and nothing is logged

### Requirement: No agent edit goes unlogged
When the log cannot be written, or holds 5 MB already, the edit SHALL be refused with nothing changed.

#### Scenario: Log full
- **WHEN** the log already holds 5 MB
- **THEN** the edit is refused with a message to archive or remove the log

### Requirement: The person sees why
A direct edit SHALL put `agent: <reason>` in the status line, and a suggestion SHALL show the reason in the review where the person accepts or rejects it.

#### Scenario: Suggestion with reason
- **WHEN** the agent proposes a change with `suggest`
- **THEN** the review shows the agent's reason beside Accept and Reject

### Requirement: The log can be read back
`agent_log` SHALL list the newest entries, as many as asked (10 by default), optionally only those whose address contains a given text, one line each with time, mode, address, reason, sources and what they answer.

#### Scenario: Reading the log
- **WHEN** the agent or person asks `agent_log` after two edits
- **THEN** both appear, newest first
