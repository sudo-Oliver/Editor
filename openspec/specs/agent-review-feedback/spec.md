# agent-review-feedback Specification

## Purpose

TBD - created by archiving change agent-academic-integrity. Update Purpose after archive.

## Requirements

### Requirement: Feedback is listed with its origin
`review_list` SHALL list every open piece of feedback (with `status: all` also resolved comments): comments and suggestions of the project's review state with author, role, time, the address of the commented text and the text, and markers in the text (todo notes, also commented-out ones, and TODO, NOTE, REVIEWER and PROF comments in LaTeX, Typst and Markdown) with their address. Each item SHALL carry a stable id. The answer SHALL end with how many items were open and which sources were read.

#### Scenario: Supervisor comment
- **WHEN** a reviewer left a comment on a sentence in a review session
- **THEN** it is listed with its id, the reviewer's name and role, the address of the sentence and the comment

#### Scenario: Hidden todo note
- **WHEN** the text holds `%\todo{Zeitform checken}`
- **THEN** it is listed as a commented-out todo note with its line

### Requirement: Feedback in context
`review_context` SHALL return one item by its id together with its thread and the unit of text it points at.

#### Scenario: Context of a comment
- **WHEN** the agent asks for the context of a comment id
- **THEN** the comment and the section it points at are returned

### Requirement: The agent never closes feedback
The agent tools SHALL offer no way to resolve, edit or delete feedback. The agent answers feedback only by proposing an edit with `answers` set to the item's id.

#### Scenario: No resolve tool
- **WHEN** an agent looks for a tool to resolve a comment
- **THEN** none exists, and the instructions tell it to propose a suggestion instead
