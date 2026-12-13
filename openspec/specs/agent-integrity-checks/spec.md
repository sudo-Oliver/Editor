# agent-integrity-checks Specification

## Purpose

TBD - created by archiving change agent-academic-integrity. Update Purpose after archive.

## Requirements

### Requirement: A claim is attributed only when the library supports it
`check_claims` SHALL take claims as text, cite key and optionally an exact quote and page. For each claim it SHALL look for support in the source's highlights, notes and abstract, then in the library's full text through the source add-on, then in the bibliography entry, and answer SUPPORTED with where it was found and the matching passage, WEAK with why, or NOT FOUND in the library.

#### Scenario: True claim
- **WHEN** a claim restates what a highlight of the source says
- **THEN** the verdict is SUPPORTED with the highlight's page and text

#### Scenario: Invented claim
- **WHEN** a claim states a figure that no passage of the source holds
- **THEN** the verdict is NOT FOUND in the library

### Requirement: Unknown keys and the reminder
A claim whose key is not in the bibliography SHALL be refused. Every answer SHALL end with the reminder that NOT FOUND means the claim must not be attributed to that key.

#### Scenario: Invented key
- **WHEN** a claim names a key that the bibliography does not hold
- **THEN** that claim is refused

### Requirement: How support is matched
An exact quote SHALL be found as written, spacing, case and LaTeX commands aside. Without a quote, a passage SHALL support a claim when it holds at least 60 percent and at least three of the claim's distinctive content words, and weakly at 30 percent and two; words of the source's title SHALL NOT count, and a claim that shares words only with the title SHALL be NOT FOUND.

#### Scenario: Title words only
- **WHEN** a claim shares only words of the source's title with it
- **THEN** the verdict is NOT FOUND in the library

### Requirement: Text close to a source is pointed out
`similarity_check` SHALL take text or an address and, for each sentence of eight or more words outside quotation marks, compare it with the best full-text hits of the library. It SHALL report a sentence that shares at least half of its word 5-grams with a passage as CLOSE to that source unless the sentence cites it, and SHALL report quotations of five or more words that cite nothing.

#### Scenario: Copied sentence
- **WHEN** a sentence repeats a passage of a library PDF without quotation marks and citation
- **THEN** it is reported as CLOSE to that source with the passage

#### Scenario: Quote without citation
- **WHEN** a quotation of five words or more is followed by no citation
- **THEN** it is reported as a quote without citation

### Requirement: The similarity check states its limits
`similarity_check` SHALL state the scope it searched and that neither the internet nor works outside the library were searched, and SHALL say when its cap of 40 searches per call cut the check short.

#### Scenario: Long chapter
- **WHEN** a chapter has more long sentences than the cap allows
- **THEN** the answer says at which sentence the check stopped

### Requirement: The paper's own copy is named, not hidden
When one source accounts for at least three close matches and half of the sentences checked, the answer SHALL say that this looks like a copy of the text itself in the library and how to leave it out with `exclude`, and SHALL still list the matches. Keys given in `exclude` SHALL be left out and named as left out.

#### Scenario: Own thesis in the library
- **WHEN** the person's earlier PDF of the same chapter is in the library
- **THEN** the answer names it as likely the text itself and offers `exclude`
