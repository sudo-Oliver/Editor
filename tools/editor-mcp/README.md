# editor-mcp

An MCP server over stdio that lets an AI tool such as Claude Code work on the
project that Editor has open: map it, read a section, search the bibliography,
check quotes, change a unit, build and read the errors. It talks to the running
Editor over a local socket.

It lives outside the cargo workspace and builds on its own.

## Build

```sh
cargo build --release --manifest-path tools/editor-mcp/Cargo.toml
```

The program is `tools/editor-mcp/target/release/editor-mcp` (`editor-mcp.exe`
on Windows).

## Use it with the installed app

1. In Editor, open Settings and turn on "Let AI tools work on this project".
   It is off by default; while off, the editor opens no port and writes no
   token file.
2. Register the server with Claude Code, with the full path to the program:

   ```sh
   claude mcp add editor -- /path/to/editor-mcp
   ```

   Or put a `.mcp.json` into the project (or any folder Claude Code runs in):

   ```json
   {
     "mcpServers": {
       "editor": { "command": "/path/to/editor-mcp" }
     }
   }
   ```

3. Open the project in Editor and start Claude Code. The tools act on the
   project that Editor shows.

## Tools

| Tool | What it does |
|------|--------------|
| `workspace_map` | Files, sections, figures, tables, bibliography files and build state. Start here. |
| `read_unit` | One unit by address instead of a whole file. Unsaved text counts. |
| `cite_search` | Bibliography search: `key \| authors (year) \| title`. Only these keys exist. |
| `find_text` | Ranked search of the text, by section. |
| `context_pack` | Matching sections plus a one-line overview of the rest, within a character budget. |
| `verify` | Checks quotes (are in the text), keys (are in the bibliography) and labels (are defined). |
| `source_info` | One source from the person's library through the Zotero add-on: notes, highlights with page and comment, the entry's fields. Says so when no add-on answered. |
| `source_text` | The text of one source from the library (the indexed text of its PDF) through the add-on: passages around a query with their page, or the beginning, with the scope read. Says so when no add-on answered. |
| `source_search` | Full-text search of the library through the add-on, `key \| snippet`, with the scope searched. |
| `check_claims` | Before attributing a sentence to a source: SUPPORTED (with the passage and page), WEAK or NOT FOUND in the library. |
| `similarity_check` | Sentences that come close to a library source without quotation marks and citation, quotes without citation, and the scope searched. `exclude` leaves out keys such as the paper's own PDF. |
| `review_list` | Feedback with ids: review comments and suggestions, todo notes (also commented out) and TODO/REVIEWER/PROF markers. |
| `review_context` | One piece of feedback with the text it points at. |
| `paper_audit` | Deterministic checks: claims without citation, acronyms, labels, bibliography gaps, numbers, leftovers, section budget. Each finding with file, line and exact text. |
| `agent_log` | What the agent changed, when, why and on which sources (`.editor/agent-log.jsonl`). |
| `patch_unit` | Replace, append or insert at an address. Needs `reason` and `sources` (and `answers` for feedback). `dry_run` checks only; `suggest` proposes the change in the review instead of applying it. |
| `build_diagnostics` | Errors and warnings of the last build, one line each. |
| `build_and_diagnose` | Builds, waits, answers `OK` or the error lines. |
| `pdf_inspect` | One page of the built PDF: text, layout problems (`boxes`) or a small picture. |
| `ui_navigate` | Shows the person a place: opens the file, moves the cursor, optionally the PDF. |
| `project_action` | `save_all`, `git_checkpoint` (a commit, never a push) or `refresh_citations`. |

Addresses:

- `sec:<file>#<title>` (or `sec:<title>`): a section with its subsections.
- `lines:<file>:<from>-<to>`: lines, counted from 1.
- `bib:<key>`: one bibliography entry.
- `file:<path>`: a whole file.
- `preamble`: everything before `\begin{document}`.

## Safety

- The editor listens on 127.0.0.1 only.
- The port and a random token are in `automation.json` in the editor's data
  folder, readable by this user only. Every connection sends the token first.
- Only the project's text files are reachable; paths outside the project are
  refused.
- `patch_unit` is one undo step and stays unsaved, so the person sees it and
  presses Undo to take it back. It is refused, with nothing changed, when it
  leaves a brace, a `\begin` environment or a `$` open, or cites a key the
  bibliography does not have.
- With `suggest`, the file stays unchanged until the person accepts the change
  in the review.
- Every applied or suggested edit needs a reason and existing sources and is
  logged in the project's `.editor/agent-log.jsonl`; an edit that cannot be
  logged is refused.
- The agent cannot resolve or delete feedback; it answers with suggestions.
- Facts about sources come from the person's own library only. Nothing here
  searches the internet, and the checks say which scope they searched.
- Turning the setting off closes the door again at once.

## Development tools

`editor_launch`, `editor_state`, `editor_type`, `editor_keys`,
`editor_action`, `editor_actions`, `editor_click`, `editor_hover`,
`editor_screenshot`, `editor_open`, `editor_log` and `editor_quit` drive the
editor like a person would, to test the editor itself. They need an editor
built with the cargo feature `automation`, which no release has:

```sh
cargo build -p app --features addons,automation
```

`editor_launch` starts it with its own settings folder (`EDITOR_HOME`), so a
test never touches the user's data. Quit an installed Editor first: a second
editor hands its project to the running one and ends. The repo's `.mcp.json`
registers this server for Claude Code.

## Troubleshooting

- "No editor with automation runs": there is no `automation.json`. Turn on
  "Let AI tools work on this project" in Settings, with Editor running.
- The setting is on but nothing answers: the editor quit or crashed, or the
  file is from an older run. Start Editor again.
- Refused, bad token, or the connection drops: the token changes at each start
  of the editor. Restart the MCP server (in Claude Code, reconnect it with
  `/mcp`).
- Connections are refused although the editor runs: the setting is off. Turn it on again.
- A patch is refused: read the reason; it names the unbalanced brace,
  environment or `$`, or the unknown key. Use `cite_search` for keys.
- The editor ends at once on `editor_launch`: another Editor is running and got
  the project.
