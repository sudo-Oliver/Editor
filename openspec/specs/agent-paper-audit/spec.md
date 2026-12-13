# agent-paper-audit Specification

## Purpose

TBD - created by archiving change agent-academic-integrity. Update Purpose after archive.

## Requirements

### Requirement: The audit is deterministic and exact
`paper_audit` SHALL run without a model or network and report each finding as one line with the check, the file and line, a message and the exact text, most serious first, up to a limit (40 by default). It SHALL accept a scope (the project, a file or a section) and a list of checks. It SHALL end with the number of findings per check and the checks that did not run, so a clean result never reads as a bare "ok".

#### Scenario: Clean section
- **WHEN** a section has no findings
- **THEN** the answer says so and names the checks that ran

### Requirement: Claims without a citation
The audit SHALL report sentences of prose that state an empirical or attributed claim (numbers with percent or units, phrases such as "studies show", "according to", "significantly", "state of the art", and their German equivalents) without a citation in the same or the next sentence, naming the trigger. Headings, captions, math and code SHALL NOT count as prose.

#### Scenario: Unsupported number
- **WHEN** a sentence says that a method is 40 percent faster and cites nothing
- **THEN** it is reported as a claim without citation with the trigger

### Requirement: Acronyms, labels and bibliography
The audit SHALL report acronyms used before they are defined or defined twice, leaving identifiers in code (such as `\texttt`, `\verb`, `\lstinline`) out; undefined and duplicate labels, figures and tables never referenced, and mixed reference styles; bibliography entries never cited, cited entries lacking the fields their type needs, the same DOI or title twice, and years in the future.

#### Scenario: Duplicate label
- **WHEN** two sections carry the same label
- **THEN** both places are reported

#### Scenario: Code identifier
- **WHEN** `\texttt{WHERE}` appears in the text
- **THEN** WHERE is not reported as an undefined acronym

### Requirement: Numbers, leftovers and budget
The audit SHALL report the same quantity written in different forms, leftover placeholders (todo notes, TODO, XXX, `??`, Lorem ipsum), mechanical style slips, and per top-level section its share of the words, flagging very small or very large shares, and the total against a word limit when one is given.

#### Scenario: Placeholder left
- **WHEN** the text still holds "Lorem ipsum"
- **THEN** it is reported with its line
