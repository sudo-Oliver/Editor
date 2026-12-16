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

- `patch_unit` with `suggest`: the change goes into the review
  (`review.rs`) instead of the text; the file stays unchanged until accepted.
- Grounding: `find_text` (ranked over sections), `context_pack` (budgeted
  context: matching sections in full, the rest as one line each) and `verify`
  (quotes, keys, labels checked against the project).
- `build_and_diagnose`, `pdf_inspect` (`agent_pdf.rs`: text, layout boxes, small picture),
  `ui_navigate` and `project_action` (`agent_nav.rs`: save_all,
  git_checkpoint without push, refresh_citations).
- The bridge is confined to the project's text files.
- `source_text` (`agent_sources.rs`): the indexed text of one source from
  the library through the add-on (`HostMessage::SourceText`, feature and
  event `source_text`): the beginning, or up to 5 passages around a query,
  with page when the text marks pages and a `scope:` line. Without an
  answer it says so. `check_claims` reads it for a claim the notes,
  highlights and full-text search left unbacked.
- A What's new tour step, id `ai-tools`, anchored to the Settings button of
  the left bar (`TourAnchor::Settings`).
- User documentation: `tools/editor-mcp/README.md`.

## Next

- Summary cache keyed by hash and context tiers per section (off, summary,
  full), if the packer proves too coarse.
- Quotes verified as substrings of one cited section is done by `verify` with
  `target`; nothing else open.
