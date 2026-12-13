# Agent MCP

`tools/editor-mcp` (own `Cargo.toml`, outside the workspace, `serde_json`
only) speaks MCP over stdio and the editor over a local socket
(`crates/app/src/automation.rs`). The editor side is the cargo feature
`agent`; `automation` (dev only) adds typing, clicks and screenshots.

Principle: few tools, plain-text answers, addresses instead of line guessing.
`instructions` in the handshake tells the agent to map first, read by address,
cite only keys `cite_search` returns, and reply tersely.

## Done (phase 1, read only, `crates/app/src/agent.rs`)

- `workspace_map`: files, sections (`sec:<file>#<title>`), figures, bib, build.
- `read_unit`: `sec:`, `lines:<file>:<a>-<b>`, `bib:<key>`, `file:`,
  `preamble`; unsaved text counts; budget `max_chars` with a cut note;
  nothing outside the project.
- `cite_search`: `key | authors (year) | title` from the live index.
- `build_diagnostics`: `ERR file:line message`.

## Next

2. `patch_unit` (replace/append/insert by address, one undo step, `\cite`
   keys checked against the index, brackets checked before it lands,
   optional as suggestion via `review.rs`). Check that
   `edit_keeping_selections` makes its own undo step.
3. Grounding: context tiers per section (off, summary, full) with a budget
   packer; BM25 over sections, rebuilt on save; summary cache keyed by hash;
   quotes verified as substrings of the cited section.
4. `build_and_diagnose`, `pdf_inspect`, `ui_navigate`, `project_action`.
5. Opt-in: the socket starts only when the user turns it on in Settings, so
   a release can carry feature `agent`. Until then `agent` is for development.
