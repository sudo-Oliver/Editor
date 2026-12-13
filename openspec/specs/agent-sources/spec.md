# agent-sources Specification

## Purpose

TBD - created by archiving change agent-academic-integrity. Update Purpose after archive.

## Requirements

### Requirement: Source information comes from the person's library
The editor SHALL answer `source_info` for a cite key with the entry's own fields from the bibliography and, when a source add-on answers within 3 seconds, the add-on's sections (such as notes) and every marked passage with its page, color and the person's comment. It SHALL wake add-ons that sleep before asking them. It SHALL never add content that neither the bibliography nor an add-on gave.

#### Scenario: Source add-on running
- **WHEN** the Zotero add-on is enabled and the agent asks `source_info` for a key in the library
- **THEN** the answer lists the entry's fields and the add-on's notes and highlights, each highlight as page, color, text and comment

#### Scenario: No source add-on
- **WHEN** no add-on answers within 3 seconds
- **THEN** the answer says that no source add-on answered and that only the bibliography entry is available, and lists that entry's fields

#### Scenario: Unknown key
- **WHEN** the key is not in the bibliography
- **THEN** the answer is an error that points to `cite_search`

### Requirement: Library search states its scope
The editor SHALL answer `source_search` with `key | snippet` lines from the source add-on's full-text search of the library, followed by a line naming the scope that was searched. Without an add-on answer it SHALL search the project's bibliography entries instead and say that this was the scope.

#### Scenario: Full text found
- **WHEN** the add-on finds the query in a PDF of the library
- **THEN** the answer lists the key and the snippet with its place, and the scope line says the library's full text was searched

#### Scenario: Fallback
- **WHEN** no add-on answers
- **THEN** the answer searches titles, abstracts and fields of the bibliography and the scope line says so

### Requirement: The map shows the source situation
The project map SHALL say for each bibliography file whether a reference manager keeps it, how many of its entries the text cites, list the cited keys that are missing from the bibliography, and say whether a source add-on runs.

#### Scenario: Cited key missing
- **WHEN** the text cites a key that no bibliography holds
- **THEN** the map lists that key as missing
