## Why

The owner writes conference papers and dissertations with an AI agent at
their side. In academic work a statement attributed to the wrong source, an
invented key or words copied without quotation marks can end a career. The
agent must therefore take facts about sources only from the person's own
library, every change it makes must say why and on which sources, feedback
from supervisors must reach it without losing who gave it, and mechanical
errors must be caught before a reviewer sees them.

## What Changes

- The agent reads the person's library through the source add-on (Zotero):
  notes, highlights with pages and comments, and full-text hits. Without an
  add-on it says so and falls back to the bibliography entries.
- The map tells which bibliography a reference manager keeps, how many
  entries are cited and which cited keys are missing.
- Every edit by the agent needs a reason and its sources, is logged in the
  project, and the log can be read back.
- The agent lists feedback (review comments and suggestions, todo notes and
  reviewer markers in the text) with stable ids and its context, and answers
  it only by proposing changes; it cannot resolve or delete feedback.
- A deterministic paper audit reports unsupported claims, acronyms, labels,
  bibliography gaps, inconsistent numbers, leftover placeholders and section
  budgets, each with file, line and the exact text.
- Claims are checked against the library before they are attributed, and
  new text is checked for passages that come close to a source without
  quotation and citation.

Out of scope: reading whole PDF pages of a library source (needs an
extension of the Zotero add-on, which lives in its own repository), any
check against the internet, any model or network call in the editor, and
judging the scientific quality of an argument.

Cost: no new crates; nothing runs unless the agent asks; the source tools
wait at most 3 s per add-on answer; similarity checks are capped at 40
library searches per call. The only file written is the agent log in the
project's `.editor` folder (at most 5 MB).

## Capabilities

### New Capabilities
- `agent-sources`: reading the person's library through a source add-on, and the source situation in the map.
- `agent-provenance`: reason and sources for every agent edit, the agent log and how it is read back.
- `agent-review-feedback`: feedback from people and in-text markers, listed and in context, never resolved by the agent.
- `agent-paper-audit`: deterministic mechanical audit of a paper.
- `agent-integrity-checks`: claim support against the library and similarity to library sources.

### Modified Capabilities
- `agent-bridge-tools`: the tool list grows by the tools above and the handshake instructions name the integrity rules.

## Impact

`crates/app/src/agent_sources.rs`, `agent_log.rs`, `agent_review.rs`,
`agent_audit.rs`, `agent_ground.rs`, small additions in `agent.rs`,
`automation.rs`, `workspace.rs`, `review.rs`, `collab_session.rs`, and
`tools/editor-mcp`. The add-on protocol is unchanged.
