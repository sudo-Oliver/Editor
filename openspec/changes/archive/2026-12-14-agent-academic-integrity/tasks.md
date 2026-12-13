## 1. Sources

- [x] 1.1 source_info and source_search through the source add-on, with the fallback to the bibliography
- [x] 1.2 Source situation in workspace_map
- [x] 1.3 Verify: live test with a copy of the Zotero add-on on a copy of a thesis

## 2. Provenance

- [x] 2.1 reason, sources and answers on patch_unit, refusals
- [x] 2.2 Agent log in .editor/agent-log.jsonl with the 5 MB bound, agent_log tool
- [x] 2.3 Reason in the status line and in the review title
- [x] 2.4 Verify: unit tests for the log format and live patch with and without reason

## 3. Review feedback

- [x] 3.1 review_list and review_context, no resolving tool
- [x] 3.2 Commented-out todo notes count
- [x] 3.3 Verify: marker parser tests and a live run with a review state

## 4. Paper audit

- [x] 4.1 Seven deterministic checks with file, line and exact text
- [x] 4.2 Code identifiers left out of the acronym check
- [x] 4.3 Verify: unit tests per check and a precision run on a thesis copy

## 5. Integrity checks

- [x] 5.1 check_claims with SUPPORTED, WEAK and NOT FOUND
- [x] 5.2 similarity_check with scope, cap and uncited quotes
- [x] 5.3 The paper's own copy in the library named, exclude
- [x] 5.4 Verify: live true and invented claim, unit tests for thresholds

## 6. Tool list

- [x] 6.1 Tools and handshake instructions in tools/editor-mcp
