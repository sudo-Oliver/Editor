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

- `patch_unit` (phase 2): `sec:` or `lines:` address, modes replace, append,
  insert_before, insert_after, `dry_run`. One undo step (`commit` with
  `GroupKind::Other`), unsaved, so the person sees it and presses Cmd+Z.
  Refused with nothing changed when it leaves `{`, `[` (Typst), `\begin` or
  `$` open, or cites a key the bibliography lacks (a key already in the
  replaced text may stay).
- Opt-in (phase 5): settings `agent_bridge`, off by default; Settings row
  "Let AI tools work on this project". The cargo feature `agent` is in the
  default features; the port opens and `automation.json` is written only
  while the setting is on. `automation` builds are always on.
- `editor_launch` starts the editor with its own `EDITOR_HOME` (isolated, the
  default), so tests never touch the user's settings.

## Next

2. `patch_unit` as a suggestion (tracked change) via `review.rs`, not only as
   a direct edit.
3. Grounding: context tiers per section (off, summary, full) with a budget
   packer; BM25 over sections, rebuilt on save; summary cache keyed by hash;
   quotes verified as substrings of the cited section.
4. `build_and_diagnose`, `pdf_inspect`, `ui_navigate`, `project_action`.
5. A "What's new" tour step for the setting (`tour.rs`, new id).
