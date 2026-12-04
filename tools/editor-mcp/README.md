# editor-mcp

An MCP server that lets an agent such as Claude Code use the editor the way a
person would: start it, type, press keys, run actions, click, read what it
shows and look at screenshots. It is for working on the editor: test a change
end to end, reproduce a bug, read a crash.

It is a development tool and stays out of the editor itself:

- This program lives outside the cargo workspace and builds on its own.
- The editor only listens when built with the cargo feature `automation`
  (`crates/app/src/automation.rs`). It is off by default and never part of a
  release.

## Setup

Nothing to do in Claude Code: `.mcp.json` in the repo root registers the
server, and Claude Code asks once whether to use it. The first start builds it.

For another MCP client, run it over stdio:

```sh
cargo run -q --release --manifest-path tools/editor-mcp/Cargo.toml
```

## Tools

| Tool | What it does |
|------|--------------|
| `editor_launch` | Starts the editor on a project. `build: true` builds it first with `--features addons,automation`. |
| `editor_state` | Project, active document (text, cursor, unsaved, read-only), picker rows, open dialog, status line, window size. |
| `editor_type` | Types text into what has focus. Use it for Vim commands too (`5G$`). |
| `editor_keys` | Presses keys: `enter`, `escape`, `down`, `backspace`, `cmd-s`. |
| `editor_action` / `editor_actions` | Runs an action by name / lists them, such as `workspace::Quit`. |
| `editor_click` | Clicks at logical pixels (screenshot pixels divided by `scale`). |
| `editor_hover` | Moves the pointer without clicking, as for a hover card. |
| `editor_screenshot` | The window as an image. |
| `editor_open` | Opens a file or folder. |
| `editor_log` | The editor's output; after a crash, the panic and the frames in this repo first. |
| `editor_quit` | Quits cleanly, so the next start shows no crash report. |

Every tool takes `wait_ms` to wait before acting, for a build or an add-on to
answer.

## Tips

- Quit an installed Editor first. A second editor hands its project to the
  running one and ends.
- After a crash the next start opens "Report a problem". `editor_state` shows
  it under `dialog`; close it with a click on its close button, then click into
  the document to give it the focus.
- Text that `editor_type` sends before a picker or dialog has opened goes to
  the document. Check `editor_state` between steps.

## How it works

The editor listens on 127.0.0.1 at a port it picks, and writes the port, a
random token and its process id to `automation.json` in its data folder, which
only the user can read. A connection sends the token first, then one JSON
command per line. Input is dispatched to the window as real events, and a frame
is drawn before and after each command, so focus and hit areas are current
even when the window is behind others.
