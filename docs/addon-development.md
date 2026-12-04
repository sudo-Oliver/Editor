# Building add-ons for the editor

This guide is for developers who want to extend the editor. Read it from
top to bottom once. It covers everything from a first panel in fifteen
minutes to publishing in the catalog, and it says plainly what is not
possible yet, so that nobody has to dig through the editor's code.

Contents:

1. [What you can build](#1-what-you-can-build)
2. [Design principles every add-on follows](#2-design-principles-every-add-on-follows)
3. [Your first add-on in fifteen minutes](#3-your-first-add-on-in-fifteen-minutes)
4. [How an add-on works](#4-how-an-add-on-works)
5. [The manifest, `addon.toml`](#5-the-manifest-addontoml)
6. [When your add-on starts: activation](#6-when-your-add-on-starts-activation)
7. [Permissions](#7-permissions)
8. [The protocol](#8-the-protocol)
9. [Drawing a panel](#9-drawing-a-panel)
10. [Commands, keys and menus](#10-commands-keys-and-menus)
11. [Talking to the editor: requests](#11-talking-to-the-editor-requests)
12. [Events](#12-events)
13. [Citation add-ons](#13-citation-add-ons)
14. [Storing data and secrets](#14-storing-data-and-secrets)
15. [Themes and icon themes](#15-themes-and-icon-themes)
16. [Testing and debugging](#16-testing-and-debugging)
17. [Windows and macOS](#17-windows-and-macos)
18. [Packaging and publishing](#18-packaging-and-publishing)
19. [Checklist before you publish](#19-checklist-before-you-publish)
20. [Questions people ask](#20-questions-people-ask)

---

## 1. What you can build

An add-on is a program of its own that talks to the editor. With API 2 it can:

| Kind | What it does | Example |
|------|--------------|---------|
| Panel | A button in the left rail and a panel beside the documents, drawn by the editor from a tree your program sends | A word-count dashboard, a chat with a language model |
| Commands | Actions with keys, in the right-click menu of the editor or under "New file" | "Insert a table", "From Zotero" |
| Document tools | Read the project, propose changes the user accepts block by block, compile, read the PDF and the build log | A linter, a translation helper |
| Citation sources | Offer sources in the citation picker, notes and highlights in the hover card, a banner above a linked `.bib` | The Zotero add-on |
| Dialogs and banners | A dialog above the editor, a line above one file | A DOI lookup, "This file is kept in step with …" |

What an add-on cannot do in API 2:

- **Color themes and icon themes** are not add-on kinds yet. Section 15
  explains what works today and what to do instead.
- No custom HTML, web views or own windows. The editor draws everything from
  your node tree, so every add-on looks native in the dark, light and paper
  modes.
- No new languages, grammars or language servers.
- No code inside the editor process. Your program always runs separately.

If your idea needs one of these, open an issue on GitHub before you start, so
that we can talk about it first.

---

## 2. Design principles every add-on follows

The editor is small, fast and calm. Users install add-ons because they trust
that this stays true. Every add-on in the catalog follows these rules, and
reviews check them.

### A writing tool, not an IDE

The editor is for writing: papers, theses, books, slides, in LaTeX, Typst and
Markdown. Add-ons serve that work: sources and citations, figures and tables,
reviews, language help, the build. Terminals, debuggers, test runners,
package managers for software or general-purpose code tools do not belong
in the catalog, however useful they are elsewhere. If in doubt, ask in an
issue before you build.

### Lightweight

- **Zero CPU when idle.** No polling loops, no timers that tick when nothing
  happens. Wait on stdin. If you must watch something outside the editor, as
  the Zotero add-on watches the library, check rarely (seconds, not
  milliseconds), do nothing when nothing changed, and measure.
- **Start only when needed.** Choose the narrowest activation (section 6). An
  add-on nobody needs in a project should never start there.
- **Small.** A package of one or two megabytes is normal. Do not bundle a
  browser, a runtime or a model when the system or the user has one.
- **Fast.** Answer a request in milliseconds and a keystroke in under 5 ms.
  Do heavy work once and keep the result until something changes.

### Native and quiet

- **No emojis** anywhere: not in labels, notifications, READMEs shown in the
  app or the catalog description. Use plain words. Panels, rows and actions
  can use the editor's own icons (section 9).
- **Plain words.** Write for someone who has never opened a terminal. Say
  "Save the file first", not "EIO: write failed (errno 5)". Never show stack
  traces in the panel; write them to stderr.
- **Use the editor's words.** "Project", "document", "bibliography", "build".
  Name things the way the service the user knows names them (Zotero says "My
  Library", so you say "My Library").
- **One primary button per view.** Status goes in `notify`, not in a dialog.
  Nothing blinks, nothing moves on its own.
- **No surprises.** Never change a document without the user asking. For
  larger changes use `propose_edits`, which lets the user accept or reject
  each block.

### Local-first and private

- **No account required** to use the editor or an add-on's basic function. If
  your service needs a login, the add-on works offline as far as it can and
  asks for the login only when the user reaches for that function.
- **Nothing phones home.** No analytics, no telemetry, no update checks of
  your own; the editor updates add-ons through the catalog. Network access
  only for what the user asked for, and the README says which servers it
  talks to and why.
- **Secrets go to the system keychain** through `set_secret`, never into a
  file.
- **Your data stays in your data folder** (section 14), so that uninstalling
  leaves nothing behind.

### Respect the user's work

- **Never rewrite what the user wrote.** Their citation style, preamble,
  commands and bibliography keys stay as they are. You may append, and you
  may propose changes.
- **Ask for the fewest permissions** that do the job (section 7). Each one is
  shown to the user before your add-on runs for the first time.
- **Fail gently.** If something is missing (no project, no PDF, the service
  is closed), say so in one sentence in your panel and keep working.

### Both platforms

Every published add-on runs on macOS (Apple silicon and Intel) and Windows
x64, and looks and behaves the same on both. Section 17 lists the pitfalls.

---

## 3. Your first add-on in fifteen minutes

Add-ons are written in Rust, like the editor. The crate
[`crates/addon_api`](../crates/addon_api) holds every message as a type, so
the compiler checks what you send. This example is a whole add-on: a panel
with a button that counts the words of the main document.

1. **Make a crate** outside the editor's repository:

   ```sh
   cargo new word-count && cd word-count
   ```

   `Cargo.toml`:

   ```toml
   [package]
   name = "word-count"
   version = "0.1.0"
   edition = "2024"

   [dependencies]
   addon_api = { git = "https://github.com/sudo-Oliver/Editor" }
   serde_json = "1"

   [profile.release]
   strip = true
   lto = true
   ```

2. **Write `src/main.rs`:**

   ```rust
   use std::io::{BufRead, Write};

   use addon_api::{AddonMessage, HostMessage, Node, Reply, Request};

   fn send(message: &AddonMessage) {
       let mut out = std::io::stdout().lock();
       serde_json::to_writer(&mut out, message).expect("stdout");
       out.write_all(b"\n").and_then(|()| out.flush()).expect("stdout");
   }

   fn show(text: String) {
       send(&AddonMessage::SetView {
           view: Node::Column {
               id: None,
               children: vec![
                   Node::Text { id: None, text, muted: false },
                   Node::Button { id: "count".into(), label: "Count words".into(), primary: true, enabled: true, submits: None },
               ],
           },
       });
   }

   fn main() {
       // stdin closes when the editor stops the add-on, which ends this loop.
       for line in std::io::stdin().lock().lines() {
           let Ok(line) = line else { break };
           // A message from a newer editor that this add-on does not know: skip it.
           let Ok(message) = serde_json::from_str::<HostMessage>(&line) else { continue };
           match message {
               HostMessage::Init { project: None, .. } => show("Open a project to count its words.".into()),
               HostMessage::Init { .. } => show("Count the words of the main document.".into()),
               HostMessage::Click { id } if id == "count" => {
                   send(&AddonMessage::Request { id: 1, request: Request::WordCount { path: None } });
               }
               HostMessage::Reply { id: 1, result } => match result {
                   Ok(Reply::WordCount { count }) => show(format!("{} words", count.total)),
                   Ok(_) => {}
                   Err(reason) => show(reason),
               },
               _ => {}
           }
       }
   }
   ```

3. **Write `addon.toml`** next to `Cargo.toml` (section 5 explains each key):

   ```toml
   id = "word-count"
   name = "Word count"
   version = "0.1.0"
   author = "Your name"
   description = "Counts the words of the main document."
   api = 2
   activation = "panel"
   program = "word-count"
   icon = "icon.svg"
   permissions = ["read_project"]
   ```

   and an `icon.svg` (16 by 16, `stroke="currentColor"`, `fill="none"`).

4. **Build and gather the add-on folder:**

   ```sh
   cargo build --release
   mkdir -p dist && cp addon.toml icon.svg target/release/word-count dist/
   ```

5. **Run the editor with add-ons on** (the first release ships without them):

   ```sh
   cargo run --release -p app --features addons
   ```

   Click the Add-ons button in the left rail, then "Install from file…" and
   choose the `dist` folder (or drop it onto the view). The editor copies it,
   shows its page and asks you to allow its permissions. Turn it on; its icon
   appears in the left rail and opens the panel.

6. **Change something**, build, copy and install the folder again. The editor
   stops the old version and replaces it.

What happens: the editor starts your program with the add-on's folder as the
working directory, writes an `init` line to its stdin and draws whatever
`set_view` it writes to stdout. The click comes back as a `click` line; the
program asks for the word count with a request and draws the reply. That is
the whole model. The Zotero add-on is a complete, larger example of the same
pattern.

---

## 4. How an add-on works

```
 editor                                  your program
   |  start: program in the add-on folder     |
   |----------------------------------------->|
   |  init {api, project, features, data_dir} |
   |----------------------------------------->|
   |                set_view {view}           |
   |<-----------------------------------------|
   |  click {id}                              |
   |----------------------------------------->|
   |       request {id: 1, request: ...}      |
   |<-----------------------------------------|
   |  reply {id: 1, result: {Ok: ...}}        |
   |----------------------------------------->|
   |  stdin closes: exit                      |
```

- **One process per add-on and project.** When the user opens another project,
  the editor closes stdin and starts your program again for the new one.
- **One JSON object per line**, UTF-8, ending in `\n`, on stdin and stdout.
  Flush after each line. Never print anything else to stdout; log to stderr.
- **Exit when stdin closes.** The editor stops add-ons that do not.
- **Isolation.** A crash of your program never takes the editor down. The
  panel says the add-on stopped and offers Restart. The last line of stderr
  is shown there, so make it a useful sentence.
- **No sandbox.** Your program runs with the user's rights. Permissions limit
  what the editor does for you, not what your program can do on its own. This
  is why the catalog is reviewed and why the principles above matter.
- **Limits.** A message may be up to 64 MB; a stderr line is cut at 16 KB.

---

## 5. The manifest, `addon.toml`

Every add-on folder holds `addon.toml`, the program and, ideally, an icon and
a `README.md`. Unknown keys are an error, so typos show up at once.

```toml
id = "word-goals"                  # unique, a-z 0-9 - _
name = "Word goals"                # shown in the list and on the rail button
version = "1.2.0"                  # raise it for every release
author = "Ada Example"
description = "Daily word goals for a thesis, with a quiet progress line."
api = 2                            # the protocol version you speak
editor = ">=0.2.0"                 # the oldest editor you run on (optional)
activation = ["project"]           # when it starts, section 6
program = "word-goals"             # relative to the folder; on Windows
                                   # "word-goals.exe" is found by itself
icon = "icon.svg"                  # an SVG, drawn in the theme's ink
permissions = ["read_project"]     # section 7
url_schemes = []                   # own link schemes for open_url, such as "zotero"

[[commands]]                       # section 10, as many as you need
id = "goal"
label = "Set today's word goal"
keys = ["secondary-shift-g"]
menus = ["editor"]
```

| Key | Needed | Meaning |
|-----|--------|---------|
| `id` | yes | Stable forever. The folder, the data folder, keychain entries and key bindings hang on it. |
| `name` | yes | Short, without the word "add-on". |
| `version` | yes | Semantic version. The catalog compares it to offer updates. |
| `author` | yes | Your name or your group's. |
| `description` | no | One sentence, shown in the list and in search. |
| `api` | yes | 2 today. The editor runs every version from 1 up. |
| `editor` | no | `>=X.Y.Z`. Older editors show "Needs editor X.Y.Z" and do not start it. |
| `activation` | no | One moment or a list. Defaults to `panel`. |
| `program` | yes | The file the editor starts. Must be executable on macOS (`chmod +x`). |
| `icon` | no | An SVG of 16 by 16 drawn with `currentColor`, so it follows the theme. Under 32 KB. |
| `permissions` | no | What the add-on may ask the editor for. |
| `commands` | no | Actions with labels, keys and menus. |
| `url_schemes` | no | Link schemes your own desktop program handles. `https` is always allowed. |

**The icon.** Draw it as a line icon on a 16 by 16 grid with
`stroke="currentColor"` and `fill="none"`, like the icons in
`crates/app/assets/icons`. Never hard-code a color: the editor inks it for the
dark, light and paper modes. The catalog shows the same icon, so make it
recognisable at 16 pixels.

**The README.** The details page shows your `README.md`. Say in the first
paragraph what the add-on does, then how to use it, what it needs (another
program, a login), which servers it talks to, and where its data lives.
A `CHANGELOG.md` next to it is shown on the details page as well.

---

## 6. When your add-on starts: activation

Opening your panel and running one of your commands always start your
program. `activation` adds more moments. Choose as few as possible.

| Value | Starts when |
|-------|-------------|
| `panel` | its panel first shows (the default) |
| `command` | one of its commands runs |
| `project` | any project opens; use only if you really serve every project |
| `contains:<path>` | a project that holds this file or folder opens, such as `contains:.editor/zotero.json` |
| `file:<pattern>` | a file whose name matches opens, such as `file:*.bib`; `*` is any run of characters, case is ignored |
| `language:<name>` | a file of `latex`, `bibtex` or `typst` opens |
| `citations` | the citation picker opens |

```toml
activation = ["contains:.editor/zotero.json", "citations"]
```

The Zotero add-on uses exactly this: it starts in projects linked to Zotero
and when someone cites, and never anywhere else.

---

## 7. Permissions

Requests (section 11) need the permission listed with them. The user sees each
one in plain words before your add-on first runs, and again if an update asks
for a new one; such an update stays off until the user agrees.

| Permission | The user reads | Allows |
|------------|----------------|--------|
| `read_project` | Read project files | Files, search, outline, diagnostics, PDF text and pages, Git status, word count, references |
| `edit_documents` | Change documents | Editing, creating, renaming and deleting files, proposing edits, applying fixes, managed bibliographies |
| `compile` | Save and compile | Saving, starting and stopping builds |
| `secrets` | Keep secrets in the system keychain | `get_secret`, `set_secret` |
| `citations` | Offer citations | Citation picker entries, inserting citations, adding `.bib` entries, opening PDFs and links |
| `lookup_doi` | Look up DOIs online | The DOI dialog |
| `external_access` | Lets programs outside the editor use what this add-on can | Allows nothing by itself. Declare it if you pass your powers on, for example to an AI agent through a connector. |

A request without its permission fails with a message that names the
missing permission.

---

## 8. The protocol

All messages are JSON objects. Messages from the editor carry their kind in
`"message"`; so do yours. Requests carry theirs in `"request"`, replies in
`"reply"`. Field names are `snake_case`. Unknown fields and unknown messages
must be ignored, so that a newer editor never breaks your add-on.

### Starting: `init`

The first message, always:

```json
{"message": "init", "api": 2, "project": "/Users/ada/thesis",
 "host_version": "0.2.0", "features": ["markdown", "bib_write", "..."],
 "data_dir": "/Users/ada/Library/Application Support/io.github.sudo-oliver.editor/addon-data/word-goals"}
```

- `project` is `null` without an open project; requests about files then fail.
- `features` lists what this editor can do beyond the API version. **Check
  features, not versions:** if `"cite_query"` is missing, do without full-text
  hits instead of failing. The full list is `FEATURES` in
  [`crates/addon_api/src/lib.rs`](../crates/addon_api/src/lib.rs).
- `data_dir` is your own folder (section 14).

Answer with a `set_view` if you have a panel, and a `subscribe` if you want
events.

### Messages you send

| `message` | Fields | Does |
|-----------|--------|------|
| `set_view` | `view` | Replaces the whole panel (section 9) |
| `append` | `id`, `text` | Adds text to a `text`, `code` or `markdown` node, for streaming |
| `insert` | `parent`, `index`?, `node` | Adds a child to a node with an id |
| `replace` | `id`, `node` | Replaces one node |
| `remove` | `id` | Removes one node |
| `notify` | `text`, `tone`? | A short note in the status line, such as "Saved figure" |
| `set_status` | `items` | Small facts at the top of the panel; items with `options` open a list |
| `subscribe` | `events` | Which events you want (section 12) |
| `request` | `id`, `request` | Asks the editor for something (section 11) |
| `set_dialog` | `view` or `null` | A dialog above the editor. Needs `lookup_doi` or `citations` |
| `set_citations` | `entries` | What you offer in the citation picker (section 13) |
| `citation_hits` | `query`, `hits` | Answer to `citation_query` |
| `citation_info` | `key`, `sections`, `actions` | Answer to `citation_focus` |
| `set_file_banner` | `path`, `banner` or `null` | A line above a file while it is open |

`tone` is one of `info` (default), `success`, `warning`, `danger`.

### Messages you receive

| `message` | Fields | When |
|-----------|--------|------|
| `init` | see above | first |
| `reply` | `id`, `result` | answer to your request |
| `click` | `id` | a button, check box, chip cross or status item was clicked |
| `submit` | `id`, `text` | a button with `submits` was clicked or Enter pressed in its input |
| `select` | `id`, `selected` | a select, dropdown or status option was chosen (index from 0) |
| `command` | `id`, `context` | one of your commands ran; `context` is the active file and cursor, or `null` |
| `dialog_closed` | | the user closed your dialog |
| `dropped` | `id`, `path`, `line` | a `draggable` landed in a document |
| `files_dropped` | `paths` | files were dropped on your panel |
| `image_pasted` | `path` | a picture was pasted into an input, saved as PNG |
| `lookup_doi` | `suggestion` | the user asked to look up a DOI |
| `citation_picked`, `citation_query`, `citation_focus`, `citation_action`, `banner_action` | | section 13 |
| events | | section 12 |

### Replies

Every request gets exactly one reply with the same `id`. `result` holds
either `Ok` with the answer or `Err` with a sentence you can show the user:

```json
{"message": "reply", "id": 7, "result": {"Ok": {"reply": "files", "files": ["main.tex", "refs.bib"]}}}
{"message": "reply", "id": 8, "result": {"Err": "Open a project first."}}
```

Requests are answered in any order, so keep a table from `id` to what you
meant to do. Most replies come at once; `compile` and `propose_edits` reply
when the build ends or the user decided.

---

## 9. Drawing a panel

You send a tree of nodes; the editor draws them with its own colors, fonts and
controls. You never pick colors or sizes. Every node has a `"type"`.

```json
{"message": "set_view", "view": {"type": "column", "children": [
  {"type": "text", "text": "Today: 412 of 500 words"},
  {"type": "button", "id": "refresh", "label": "Count again", "primary": true}
]}}
```

| `type` | Fields | Notes |
|--------|--------|-------|
| `column`, `row` | `children`, `id`? | Layout |
| `scroll` | `id`, `children`, `follow`? | Fills the free height. `follow: true` (default) keeps the end in view, for chats and logs; use `false` for lists |
| `text` | `text`, `id`?, `muted`? | Plain text |
| `markdown` | `text`, `id`? | Headings, emphasis, code, lists, quotes, links; streams well with `append` |
| `code` | `text`, `id`? | Monospaced block |
| `button` | `id`, `label`, `primary`?, `enabled`?, `submits`? | `submits` names an input whose text comes with the click |
| `input` | `id`, `placeholder`?, `value`?, `multiline`? | The editor keeps the text across views while the id stays |
| `select` | `id`, `options`, `selected` | All options visible, like the settings |
| `dropdown` | `id`, `options` (`label`, `description`?), `selected` | A quiet button with a list |
| `check` | `id`, `label`, `checked`, `indent`? | Sends `click`; send a new view with the new state |
| `alert` | `text` | Something that must not be missed |
| `divider` | | A line |
| `collapsible` | `id`, `title`, `children`, `open`? | Opens and closes by itself |
| `card` | `children`, `tone`?, `id`? | A framed group |
| `message` | `role` (`user`, `assistant`, `tool`, `system`), `children` | One message of a conversation |
| `chips` | `id`, `items` (`id`, `label`, `removable`?) | Small labels |
| `image` | `path`, `max_height`? | A picture file, at most as wide as the panel |
| `draggable` | `id`, `payload`, `children` | Can be dragged into a document; `payload` is `{"kind": "text", "text": …}` or `{"kind": "file", "path": …}` |

Node types an older editor does not know are skipped, not an error.

Good panels:

- Send the whole view with `set_view` when state changes, and use `append`,
  `insert`, `replace` and `remove` only for streaming and long lists. The
  editor redraws only what changed either way.
- Give inputs stable ids so the user's typing survives a new view.
- Keep one `primary` button. Put rarely used actions in a `collapsible`.
- Empty states are one muted sentence that says what to do next.

---

## 10. Commands, keys and menus

```toml
[[commands]]
id = "table"
label = "Insert a table"
keys = ["secondary-alt-t"]
menus = ["editor"]
```

- `keys` use `secondary` for Cmd on macOS and Ctrl on Windows, then `shift`,
  `alt`, `ctrl` and the key, joined by `-`. Pick keys the editor does not use;
  users can rebind them in `keymap.json` under `addon.<add-on id>.<command id>`.
- `menus`: `editor` adds it to the right-click menu of a document, `new_file`
  under "New file" in the file tree and the File menu.
- Every command is also in the command palette, while the add-on is on.
- Running a command starts your program if needed and sends
  `{"message": "command", "id": "table", "context": {...}}`.

---

## 11. Talking to the editor: requests

```json
{"message": "request", "id": 3, "request": {"request": "read_file", "path": "chapters/intro.tex"}}
```

Paths are relative to the project root. Lines and columns start at 1.

### Reading (`read_project`)

| `request` | Fields | Reply |
|-----------|--------|-------|
| `list_files` | | `files`: every file Git does not ignore |
| `read_file` | `path` | `text`: with unsaved changes if open |
| `search` | `query` | `hits`: `path`, `line`, `text` |
| `project_info` | | `project`: root, main file, language, compiler found |
| `outline` | | `outline`: each file with headings, figures, tables, labels, words; small even for a book |
| `active_file` | | `active`: path, cursor line, selected text |
| `selection` | | `selection`: cursor, selection, visible lines |
| `open_documents` | | `documents`, in tab order |
| `diagnostics` | | `diagnostics`: errors and warnings, with explanations and fixes |
| `build_log` | `max_bytes`? | `text`: the end of the last build's output |
| `bib_entries` | | `bib`: the project's bibliography entries |
| `references` | | `references`: labels and keys, where they are used, what is missing |
| `package_hints` | | `package_hints`: missing and unused LaTeX packages |
| `word_count` | `path`? | `word_count` |
| `pdf_info` | | `pdf`: pages and the page in view |
| `pdf_text` | `page`? | `text` of a page |
| `pdf_page` | `page`?, `width`? | `file`: a PNG of the page in a private folder |
| `pdf_outline`, `pdf_search` (`query`), `pdf_selection` | | bookmarks, hits, selected text |
| `source_to_pdf` | `path`, `line` | `pdf_place` (needs SyncTeX) |
| `pdf_to_source` | `page`, `x`, `y` | `source_place` |
| `reveal` | `path`, `line`?, `column`? | `done`: opens the file there |
| `git_status`, `git_diff` (`path`?, `against`?), `git_log` (`max`?) | | branch, diff, commits |

### Changing (`edit_documents`)

| `request` | Fields | Notes |
|-----------|--------|-------|
| `propose_edits` | `path`, `title`, `edits` (`old`, `new`) or `text` | **Preferred.** The user accepts or rejects each block; the reply says which |
| `cancel_review` | `path` | Ends a review without changes |
| `edit_file` | `path`, `old`, `new`, `group`? | `old` must occur exactly once. Saves nothing |
| `insert_text` | `text` | At the cursor, replacing the selection |
| `insert_at` | `path`, `line`, `column`, `text` | |
| `create_file` | `path`, `text`, `group`? | Opens it unsaved |
| `write_file` | `path`, `text` | Replaces a file; fails if its document has unsaved changes |
| `copy_into_project` | `source`, `dest` | Reply: the path it got |
| `rename_file`, `delete_file` | | Delete goes to the Trash |
| `begin_edits`, `discard_edits` | `group`? | Lets you take back a group of edits |
| `apply_fix` | `id` | A fix from `diagnostics` or `package_hints` |

### Others

| `request` | Permission | Notes |
|-----------|------------|-------|
| `save_file` (`path`), `compile` (`clean`?), `cancel_build` | `compile` | `compile` replies when the build ends |
| `get_secret` (`key`), `set_secret` (`key`, `value`) | `secrets` | Section 14 |
| `insert_citation` (`key`), `add_bib_entry` (`bibtex`, `key`?), `open_pdf` (`path`, `page`?), `open_url` (`url`) | `citations` | Section 13 |
| `sync_managed_bib`, `declare_bibliography` | `edit_documents` | Section 13 |

The exact shape of every request and reply is in
[`crates/addon_api/src/lib.rs`](../crates/addon_api/src/lib.rs) (`Request`,
`Reply`); every field there has a comment.

---

## 12. Events

Events cost the editor work, so it does that work only while someone asked:

```json
{"message": "subscribe", "events": ["active_file", "saved"]}
```

| Event | You receive |
|-------|-------------|
| `active_file` | `active_file_changed` with `path` or `null` |
| `selection` | `selection_changed` with `path`, `line`, `column`, `selected_chars`, a quarter second after the cursor stops |
| `document` | `document_changed` with `path`, half a second after typing stops |
| `saved` | `saved` with `path` |
| `build_start`, `build` | `build_started`, `build_finished` with `success`, `errors`, `warnings` |
| `diagnostics` | `diagnostics_changed` with counts |
| `project` | `project_opened` with `root`, `project_closed` |
| `citation_query`, `citation_focus` | section 13 |

Subscribe to as little as you can, and react cheaply. `document_changed` comes
often while someone writes.

---

## 13. Citation add-ons

Citations are what theses and books live or die by, so these rules are
strict:

- Never change the user's citation style, preamble, cite commands or keys.
- A key, once given, never changes and never points to another work.
- Append to the user's `.bib`; never rewrite it.

The pieces:

1. **Offer sources.** Send `set_citations` with `entries`: `key`, `detail`, and
   for sources the project lacks, `bibtex`, plus `doi`, `title`, `year`,
   `authors` and `item_type` so that the editor can recognise a work the
   project already has and show it once. When the user picks an entry you
   offered, the editor adds its BibTeX to the project's bibliography first and
   then cites it; `citation_picked` tells you which key was cited.
2. **Full-text search** (feature `cite_query`). Subscribe to `citation_query`;
   answer each `citation_query` with `citation_hits` (`key`, `snippet`).
3. **Notes and highlights** (feature `cite_info`). Subscribe to
   `citation_focus`; answer with `citation_info`: `sections` (`title`, `text`,
   `marks` with `text`, `comment`, `page`, `color`) and `actions` (`id`,
   `label`, `icon`). A click sends `citation_action`.
4. **Linked bibliographies** (feature `bib_sync`). `sync_managed_bib` keeps a
   `.bib` in step with your source; the editor keeps the user's edits to it
   and tells you what it did. A banner (`set_file_banner`) says where the file
   comes from.

The Zotero add-on implements all of this and is the reference.

---

## 14. Storing data and secrets

- **Data:** use the folder from `init.data_dir` (feature `data_dir`) for
  caches, settings and state. It belongs to you alone and is removed when the
  user uninstalls with "Also delete its data". Do not write to `~/.config`,
  the home folder or the project.
- **Project data:** if something must travel with the project through Git,
  put it in `.editor/<your id>.json` in the project and keep it small, free
  of absolute paths and free of secrets. The file tree hides `.editor`.
- **Secrets:** tokens and passwords go through `set_secret` and `get_secret`
  (permission `secrets`). They live in the macOS keychain or the Windows
  Credential Manager under your add-on's id and are removed on uninstall.

---

## 15. Themes and icon themes

**Color themes and icon themes are not add-on kinds in API 2.** An add-on
cannot change the editor's colors or file icons, and it must not try to, for
example by writing into the editor's settings or asset folders. That would
break with every update and is rejected in review.

What works today:

- **Color themes through Neovim.** The theme picker in Settings lists the
  editor's own themes and every colorscheme of the user's Neovim, if Neovim is
  installed. So the way to ship a color theme now is to publish it as a Neovim
  colorscheme. The editor reads these highlight groups, so define all of them:
  `Normal`, `NormalFloat`, `Pmenu`, `PmenuSel`, `WinSeparator`, `FloatBorder`,
  `TabLine`, `TabLineSel`, `TabLineFill`, `NonText`, `Directory`, `CursorLine`,
  `CursorLineNr`, `LineNr`, `Visual`, `Search`, `Cursor`, `Comment`,
  `Keyword`/`@keyword`, `Statement`, `Function`/`@function`, `String`/`@string`,
  `Number`/`@number`, `Constant`, `Type`/`@type`, `@markup.math`, `Special`,
  `Title`/`@markup.heading`, `Error`, `WarningMsg`, `DiagnosticError`,
  `DiagnosticWarn`, `DiagnosticOk`, `DiagnosticVirtualTextError`, `StatusLine`.
  The editor checks contrast and adjusts colors that would be hard to read.
  Paper mode keeps its own ink and is not themed.
- **File icons** are part of the editor. If a file type of papers and their
  projects lacks a good icon, open an issue or a pull request against this
  repository with an SVG that follows the rules for icons in section 5.

What a future theme kind will expect, so you can prepare:

- A theme sets roles (background, text, accent, error, syntax groups), not
  individual widgets, and comes in a dark and a light variant.
- Every text color passes contrast against its background.
- Icons are line icons on a 16 by 16 grid, drawn with `currentColor`.
- No images, fonts or sounds bundled for decoration.

If you want to build themes, open an issue and tell us what you need. The
theme kind will be designed with the first people who use it.

---

## 16. Testing and debugging

- **Isolated runs.** `EDITOR_HOME=/tmp/editor-test cargo run -p app --features addons`
  puts settings, add-ons and data into that folder, so your tests never touch
  your real setup.
- **Run your program by hand.** It is a plain program: pipe an `init` line
  into it and watch what it prints.

  ```sh
  echo '{"message":"init","api":2,"project":null,"features":[]}' | target/release/word-count
  ```

- **Logs.** Write to stderr. If your add-on stops, its panel shows the last
  stderr line and a Restart button.
- **Bad output.** A line that is not valid JSON or not a known message is
  reported in the panel. Never write debug output to stdout.
- **Idle check.** With the editor idle and your add-on running, Activity
  Monitor (or `top -pid <pid>`) must show 0.0 % CPU for your process.
- **Unit tests for Rust add-ons:** the `addon_api` types round-trip, so you can
  build `HostMessage` values, feed them to your handler and assert on the
  `AddonMessage` values it returns. The Zotero add-on does this.
- **Your local catalog.** `EDITOR_ADDON_CATALOG=file:///path/to/catalog.json`
  makes the Add-ons view read your own catalog file, with `file://` downloads,
  so you can test install, update and the details page before publishing.

---

## 17. Windows and macOS

- **Programs.** Name `program` without an extension; on Windows the editor
  also finds `<program>.exe`. One manifest serves all platforms.
- **Native programs only.** A published add-on is one compiled program per
  platform. No scripts and nothing the user must install first (no Python,
  Node or Java): Windows cannot start a script directly, and users of the
  editor never need a terminal.
- **Paths.** The editor sends paths with the platform's separator. Do not build
  paths by gluing strings with `/`. Never pass `\\?\` paths to TeX tools.
- **Line endings.** Write `\n` after each message on both systems; read lines
  with either ending.
- **Keychain.** `set_secret` uses the Credential Manager on Windows, so the
  same code works.
- **Universal on the Mac.** Build for Apple silicon and Intel; the editor ships
  on both.

---

## 18. Packaging and publishing

The catalog is [`sudo-Oliver/editor-addons`](https://github.com/sudo-Oliver/editor-addons).
It lists every published add-on with its downloads and their checksums; the
editor reads it only while the Add-ons view is open.

### A package

A package is a `.tar.gz` per platform holding the add-on folder's files at its
root: `addon.toml`, the program, `README.md`, the icon and optionally
`CHANGELOG.md`. Users can also install such a file directly with
"Install from file…".

The catalog repository has a script that builds all three platforms
(`darwin-arm64`, `darwin-x86_64`, `windows-x86_64`) for a Rust add-on, packs
them and writes the catalog entry, without publishing anything:

```sh
scripts/package.sh ../my-addon
# dist/my-addon-1.0.0/: three .tar.gz, README.md, entry.json
```

It needs the Rust targets `aarch64-apple-darwin`, `x86_64-apple-darwin`,
`x86_64-pc-windows-msvc` and `cargo-xwin`. An add-on built another way makes
the same three archives in its own way.

### A catalog entry

```json
{
  "id": "word-goals",
  "name": "Word goals",
  "version": "1.2.0",
  "author": "Ada Example",
  "description": "Daily word goals for a thesis, with a quiet progress line.",
  "api": 2,
  "permissions": ["read_project"],
  "editor": ">=0.2.0",
  "readme_url": "https://…/README.md",
  "icon": "<svg …>…</svg>",
  "downloads": {
    "darwin-arm64":   {"url": "https://…/word-goals-1.2.0-darwin-arm64.tar.gz",   "sha256": "…"},
    "darwin-x86_64":  {"url": "https://…/word-goals-1.2.0-darwin-x86_64.tar.gz",  "sha256": "…"},
    "windows-x86_64": {"url": "https://…/word-goals-1.2.0-windows-x86_64.tar.gz", "sha256": "…"}
  }
}
```

- Downloads must be `https`. The editor checks the SHA-256 of every download,
  unpacks only paths inside the add-on folder and refuses packages over
  200 MB.
- `icon` is the SVG text itself, so the list needs no extra download.
- The entry must match `addon.toml` (id, version, api, permissions).

### Getting into the catalog

1. Host your source in a public repository of your own, with a license.
2. Build the packages and attach them to a release of your repository.
3. Open a pull request against `editor-addons` that adds your entry to
   `catalog.json`.
4. A maintainer reviews the code, the permissions and the checklist below,
   installs it on macOS and Windows, and merges. Every update goes the same
   way.

Packages are checked but not signed; the review is what users trust, so
keep your add-on easy to review: small, readable, with few dependencies.

---

## 19. Checklist before you publish

Function

- [ ] Works with no project open, says so instead of failing.
- [ ] Works when its outside service is missing or closed, says so in one
      sentence.
- [ ] Exits when stdin closes.
- [ ] Ignores unknown messages and fields; checks `features` before using
      newer messages.

Design principles

- [ ] 0.0 % CPU while idle, measured.
- [ ] Narrowest activation; does not start in projects that do not need it.
- [ ] Fewest permissions; each one explained in the README.
- [ ] No emojis anywhere; plain words a non-programmer understands.
- [ ] One primary button per view; no hard-coded colors; icon uses
      `currentColor`.
- [ ] Never changes the user's text without being asked; bigger changes go
      through `propose_edits`.
- [ ] No account needed for the basic function; no telemetry; network use
      listed in the README.
- [ ] Data in `data_dir`, secrets in the keychain, nothing else on disk.

Release

- [ ] Packages for `darwin-arm64`, `darwin-x86_64`, `windows-x86_64`, tested on
      macOS and Windows.
- [ ] `version` raised; `CHANGELOG.md` updated.
- [ ] No local paths or secrets in the binaries (`--remap-path-prefix`).
- [ ] README: what it does, how to use it, what it needs, where data lives.

---

## 20. Questions people ask

**Which language should I use?**
Rust. `addon_api` gives you every message as a type, the programs are small,
start in milliseconds and cross-build for all three platforms from one Mac.
The protocol is plain JSON lines, so another language that compiles to a
single native program works too, but nothing that needs a runtime the user
must install.

**Can my add-on show a web page or its own window?**
No. Panels are drawn by the editor from your node tree. You can open a link
in the browser with `open_url` (permission `citations`) if the user clicks
for it.

**Can I run code when the editor starts?**
Only with `activation = ["project"]`, and only if every project needs you.
Usually `contains:`, `file:` or `language:` is the right choice.

**How do updates reach users?**
Through the catalog. Raise `version`, publish new packages, update the entry.
The Add-ons view shows the update; an update that asks for new permissions
stays off until the user agrees.

**Can I talk to other add-ons?**
Not directly. Each add-on talks only to the editor.

**Where do I ask?**
Open an issue on [sudo-Oliver/Editor](https://github.com/sudo-Oliver/Editor/issues).
