//! An MCP server over stdio that lets an agent use the editor as a person
//! would: start it, type, press keys, run actions, click, read its state and
//! look at screenshots. It talks to an editor built with the cargo feature
//! `automation` (see `crates/app/src/automation.rs`), which no release has.
//!
//! Register it with Claude Code, from the repo:
//!   cargo build --release --manifest-path tools/editor-mcp/Cargo.toml
//!   claude mcp add editor -- "$PWD/tools/editor-mcp/target/release/editor-mcp"

use std::{
    io::{self, BufRead, BufReader, Write},
    net::TcpStream,
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

use serde_json::{Value, json};

const PROTOCOL: &str = "2025-06-18";

/// Sent at the handshake, so that an agent works lean in any project.
const INSTRUCTIONS: &str = "Editor: a LaTeX/Typst/Markdown writing app, already open on the user's project.\n\
workspace_map first. It lists files, sections (address sec:<file>#<title>), figures, bib and build state.\n\
read_unit by address (sec:, lines:<file>:<a>-<b>, bib:<key>, preamble). Never read whole files.\n\
patch_unit to edit by address: one Cmd+Z step, unsaved, refused if braces or cite keys break. ALWAYS give `reason` (why) and `sources` (cite keys, sec:/lines: addresses that justify the text; they must exist), and `answers` when it resolves a review comment: every change is logged for the author (agent_log shows the trail).\n\
cite_search before citing: only keys it returns exist. find_text or context_pack to locate what the paper says; verify quotes and keys before you state them. Never invent a key or a quote.\n\
review_list shows feedback from supervisors and reviewers (review comments, suggestions, \\todo and TODO/REVIEWER markers) with ids; review_context id gives one with its text. Work it in by proposing suggestions with `answers` set to the comment id; never mark a comment resolved yourself, the person decides.\n\
Facts about sources (what a work says, its notes, highlights, pages) come only from source_info <key>, source_search <query>, cite_search and read_unit bib:<key>; never from memory or a web search. workspace_map says which add-on serves the library and which cited keys are missing. If the library does not have it, say so; do not guess.\n\
Read the source with source_text <key> <query> before quoting or attributing anything to it; quote only words it returns.\n\
Integrity: attribute to a source only what check_claims marks SUPPORTED; run similarity_check on every new paragraph; a source's own words go in quotation marks with their citation.\n\
build_diagnostics for errors, one line each. build_and_diagnose builds and waits. pdf_inspect to check a built page (text, boxes, image). ui_navigate shows the user a place; project_action saves or checkpoints. paper_audit before declaring a section finished. Reply tersely.";

fn main() {
    let stdin = io::stdin();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(id) = message.get("id").cloned() else {
            // A notification, such as `notifications/initialized`.
            continue;
        };
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let result = match message.get("method").and_then(Value::as_str).unwrap_or("") {
            "initialize" => Ok(json!({
                "protocolVersion": params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "editor", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools() })),
            "tools/call" => Ok(call(params.get("name").and_then(Value::as_str).unwrap_or(""), params.get("arguments").cloned().unwrap_or(json!({})))),
            method => Err(json!({ "code": -32601, "message": format!("unknown method {method}") })),
        };
        let reply = match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
        };
        let mut out = io::stdout().lock();
        writeln!(out, "{reply}").ok();
        out.flush().ok();
    }
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    let mut properties = properties;
    properties["wait_ms"] = json!({ "type": "integer", "description": "Wait this long before acting, for the editor to catch up (max 10000)." });
    json!({ "name": name, "description": description, "inputSchema": { "type": "object", "properties": properties, "required": required } })
}

fn tools() -> Vec<Value> {
    vec![
        tool(
            "editor_launch",
            "Start the editor (a build with --features automation) on a project folder or file. Returns once it listens. Its output and any crash go to a log that editor_log reads. Quit an installed Editor first: a second editor hands the project to the first and ends.",
            json!({
                "project": { "type": "string", "description": "Folder or file to open." },
                "build": { "type": "boolean", "description": "Build it first with `cargo build -p app --features addons,automation`." },
                "isolated": { "type": "boolean", "description": "Own settings and data in a temporary folder (default), so the user's Editor and its data stay untouched. false uses the user's." },
                "setup": { "type": "boolean", "description": "Isolated only: start as a fresh install, with the setup, which holds the project back until it is done. Default: as an editor that ran before, the project open at once." },
                "binary": { "type": "string", "description": "The editor program. Default: target/debug/editor of the repo this tool lives in." },
            }),
            &[],
        ),
        tool(
            "editor_state",
            "The open project, the active document with its text and cursor, the picker with its rows, an open dialog (which takes the keys), the status line and the window size.",
            json!({}),
            &[],
        ),
        tool("editor_log", "The end of the editor's log since editor_launch. After a crash, the panic message and the frames in this repo's crates first.", json!({ "lines": { "type": "integer", "description": "How many lines from the end, 80 by default." } }), &[]),
        tool("editor_quit", "Quit the editor cleanly, so that its next start shows no crash report.", json!({}), &[]),
        tool("editor_type", "Type text into what has focus, as keystrokes. Newlines press Enter.", json!({ "text": { "type": "string" } }), &["text"]),
        tool(
            "editor_keys",
            "Press keys, space-separated, in GPUI notation: `enter`, `escape`, `down`, `cmd-s`, `ctrl-shift-p`, `secondary-k`.",
            json!({ "keys": { "type": "string" } }),
            &["keys"],
        ),
        tool(
            "editor_action",
            "Run an action by name, such as `editor::Save` (see editor_actions).",
            json!({ "name": { "type": "string" }, "data": { "type": "object", "description": "The action's fields, if it has any." } }),
            &["name"],
        ),
        tool("editor_actions", "The names of all actions the editor knows.", json!({}), &[]),
        tool(
            "editor_click",
            "Click at a point of the window, in logical pixels from its top left (screenshot pixels divided by its scale).",
            json!({
                "x": { "type": "number" },
                "y": { "type": "number" },
                "button": { "type": "string", "enum": ["left", "right"] },
                "count": { "type": "integer", "description": "2 for a double click." },
                "cmd_key": { "type": "boolean", "description": "Hold Cmd (Ctrl on Windows) while clicking." },
            }),
            &["x", "y"],
        ),
        tool(
            "editor_hover",
            "Move the pointer to a point of the window without clicking, as for a hover card. Logical pixels.",
            json!({ "x": { "type": "number" }, "y": { "type": "number" } }),
            &["x", "y"],
        ),
        tool("editor_screenshot", "A picture of the window as the editor draws it now.", json!({}), &[]),
        tool(
            "workspace_map",
            "The project in a screenful: files with lines and words, sections as `L<line> <level> <title>` (address: `sec:<file>#<title>`), figures, tables, bibliography files and build state. Start here.",
            json!({ "detail": { "type": "string", "enum": ["outline", "files"], "description": "`files` leaves out the sections." } }),
            &[],
        ),
        tool(
            "read_unit",
            "Read one unit of the project by address instead of a whole file: `sec:<file>#<title>` (or `sec:<title>`), `lines:<file>:<from>-<to>` (from 1), `bib:<key>`, `file:<path>` or `preamble`. Unsaved text counts. Long units are cut with a note.",
            json!({ "target": { "type": "string" }, "max_chars": { "type": "integer", "description": "12000 by default." } }),
            &["target"],
        ),
        tool(
            "cite_search",
            "Search the project's bibliography. Returns `key | authors (year) | title`. Only these keys exist: cite nothing else.",
            json!({ "query": { "type": "string", "description": "Words of author, year, title or venue." }, "limit": { "type": "integer", "description": "8 by default." } }),
            &["query"],
        ),
        tool(
            "source_info",
            "What the user's own library (the source add-on, such as Zotero) holds on one source: authors, year, title, abstract, notes, highlights with page, color and comment, and its actions. Takes a key from cite_search. Without an add-on it says so and gives only the bibliography entry. Never use the web for a source's facts.",
            json!({ "key": { "type": "string", "description": "A bibliography key." } }),
            &["key"],
        ),
        tool(
            "source_text",
            "Read the text of one source in the user's library (the indexed full text of its PDF, through the source add-on). With a query: up to 5 passages around the best matches, each with its page when known. Without: the beginning of the text. Starts with a `scope:` line saying what was read. Without an add-on or text it says so: then do not quote or attribute.",
            json!({
                "key": { "type": "string", "description": "A bibliography key from cite_search." },
                "query": { "type": "string", "description": "Words or a phrase to find; empty for the beginning." },
                "around": { "type": "integer", "description": "Characters per passage: 1500 by default (at most 6000); for the beginning 4000 (at most 20000)." }
            }),
            &["key"],
        ),
        tool(
            "source_search",
            "Search the full text of the user's library (the source add-on) for a passage or topic. Returns `key | snippet with the place in the PDF` and states the scope searched. Without an add-on it searches only the project's bibliography entries and says so.",
            json!({ "query": { "type": "string", "description": "Three letters or more." }, "limit": { "type": "integer", "description": "10 by default." } }),
            &["query"],
        ),
        tool(
            "patch_unit",
            "Change one unit by its address (`sec:<file>#<title>` or `lines:<file>:<from>-<to>`). The change is one Cmd+Z step and stays unsaved, so the person sees it in the editor. Refused, with nothing changed, when it leaves a { or $ or \\begin open or cites a key that is not in the bibliography. `replace` swaps the unit (a section with its heading and subsections); `append`/`insert_after` add after it, `insert_before` before. Read the unit first; use dry_run to check without changing.",
            json!({
                "target": { "type": "string" },
                "mode": { "type": "string", "enum": ["replace", "append", "insert_before", "insert_after"], "description": "replace by default." },
                "content": { "type": "string", "description": "The new text, as it should stand in the file." },
                "dry_run": { "type": "boolean" },
                "reason": { "type": "string", "description": "Required: one or two sentences, why this change. It is logged for the author and shown where they decide." },
                "sources": { "type": "array", "items": { "type": "string" }, "description": "What justifies the text: cite keys, sec: or lines: addresses. They must exist." },
                "answers": { "type": "string", "description": "Optional: id or short text of the review comment this change answers." },
                "suggest": { "type": "boolean", "description": "Propose instead of apply: the person sees the change in the editor and accepts or rejects each block; the file stays unchanged until then." },
            }),
            &["target", "content", "reason"],
        ),
        tool(
            "agent_log",
            "The trail of agent changes in this project, newest first: `<time> <mode> <target> -- <reason> [sources] [answers]`. Read only.",
            json!({ "limit": { "type": "integer", "description": "10 by default." }, "target": { "type": "string", "description": "Only entries whose target contains this." } }),
            &[],
        ),
        tool(
            "find_text",
            "Search the TEXT of the project (not the bibliography) by words, ranked by relevance over sections. Returns `sec:<file>#<title> L<a>-<b> | best matching line`. Use it to find where something is written or whether it is, before claiming it.",
            json!({ "query": { "type": "string" }, "limit": { "type": "integer", "description": "6 by default." } }),
            &["query"],
        ),
        tool(
            "context_pack",
            "The context for a question in a budget of characters: sections that match the query in full (best first, cut with a note), every section as one line with its first sentence, and what did not fit. Use it instead of reading chapters. Without a query: the overview only.",
            json!({ "query": { "type": "string" }, "budget_chars": { "type": "integer", "description": "8000 by default, 1000 to 100000." } }),
            &[],
        ),
        tool(
            "verify",
            "Check what you are about to write against the project: `quotes` must stand in the text (spacing, case and LaTeX commands ignored; `target` limits them to a section), `keys` must be in the bibliography, `labels` must be defined. Answers FOUND/ok or NOT IN THE TEXT / NOT IN THE BIBLIOGRAPHY / NOT DEFINED. Never state that the paper says something that this does not confirm.",
            json!({
                "quotes": { "type": "array", "items": { "type": "string" } },
                "target": { "type": "string", "description": "A section address or part of its title." },
                "keys": { "type": "array", "items": { "type": "string" } },
                "labels": { "type": "array", "items": { "type": "string" } },
            }),
            &[],
        ),
        tool(
            "paper_audit",
            "Mechanical audit, deterministic, no model: claims without a citation, acronyms used before definition or twice, undefined/duplicate/unreferenced labels, bib entries unused or lacking fields or twin, numbers written two ways, style slips (e.g. without comma, contractions, TODO, ??), section word budget. One line per finding: `<check> <file>:<line> <message> :: <exact text>`, most serious first, then a summary that names the checks that ran. Run it before declaring a section finished and fix what it names.",
            json!({
                "scope": { "type": "string", "description": "project (default), a file path, or sec:<file>#<title>." },
                "checks": { "type": "array", "items": { "type": "string", "enum": ["uncited", "acronyms", "refs", "bib", "numbers", "style", "budget"] }, "description": "All by default." },
                "limit": { "type": "integer", "description": "40 findings by default." },
                "max_words": { "type": "integer", "description": "Word limit of the whole paper, for the budget check." },
            }),
            &[],
        ),
        tool(
            "review_list",
            "Feedback from supervisors, professors and reviewers, one line each: `<id> | <kind> | <author (role, date)> | <address> | <text>`. Sources: comments and suggestions of the review state, and markers in the text (\\todo, % TODO / NOTE / REVIEWER / PROF, Typst //, Markdown comments). The last line says how many are open and what was read. The id is stable. Read only.",
            json!({ "status": { "type": "string", "enum": ["open", "all"], "description": "open by default; all adds resolved comments." }, "limit": { "type": "integer", "description": "30 by default, max 200." } }),
            &[],
        ),
        tool(
            "review_context",
            "One piece of feedback by its id (from review_list): the full comment with its thread and the section it points at, so no further reading is needed. Answer it with patch_unit and `answers`; never resolve it yourself.",
            json!({ "id": { "type": "string" } }),
            &["id"],
        ),
        tool(
            "check_claims",
            "Before attributing a statement to a source: checks each claim against the user's library (notes, highlights, full text via the source add-on) and the bib entry. Answers per claim SUPPORTED <where, page> with the passage, WEAK <why>, or NOT FOUND in the library (then do not attribute it). Up to 20 claims.",
            json!({ "claims": { "type": "array", "items": { "type": "object", "properties": {
                "text": { "type": "string", "description": "The sentence you want to write." },
                "key": { "type": "string", "description": "The cite key you attribute it to." },
                "quote": { "type": "string", "description": "The source's exact words you rely on, if any." },
                "page": { "type": "string" },
            }, "required": ["text", "key"] } } }),
            &["claims"],
        ),
        tool(
            "similarity_check",
            "Finds sentences that copy a source without quotation marks (CLOSE to <key>: word 5-gram overlap with the library's full text) and quotations without a citation. Give `text`, or `target` (sec:/lines: address). States the scope searched: the user's library, never the internet. At most 40 searches per call.",
            json!({ "text": { "type": "string" }, "target": { "type": "string" }, "exclude": { "type": "array", "items": { "type": "string" }, "description": "Keys to leave out, such as the user's own paper in the library." } }),
            &[],
        ),
        tool("build_diagnostics", "Errors and warnings of the last build, one line each: `ERR file:line message`. No log.", json!({}), &[]),
        tool(
            "pdf_inspect",
            "The built PDF, one page. mode text (default): its text, with page count. boxes: only layout problems (text outside the page, overlapping text), or ok. image: a small picture.",
            json!({ "page": { "type": "integer", "description": "From 1." }, "mode": { "type": "string", "enum": ["text", "boxes", "image"] }, "max_chars": { "type": "integer", "description": "Cut text mode here (default 6000)." } }),
            &["page"],
        ),
        tool("build_and_diagnose", "Build the project, wait for it to end, answer `OK (<ms>, <pages>p)` or `ERR file:line message` lines.", json!({ "wait_seconds": { "type": "integer", "description": "Default 60, max 300." } }), &[]),
        tool(
            "ui_navigate",
            "Show the user a place: opens the file, puts the cursor on the unit's first line, optionally moves the PDF there.",
            json!({ "target": { "type": "string", "description": "sec:<file>#<title>, lines:<file>:<a>-<b> or file:<path>." }, "show_pdf": { "type": "boolean" } }),
            &["target"],
        ),
        tool(
            "project_action",
            "A safe project action: save_all, git_checkpoint (commit of all changes, needs `message`, never pushes) or refresh_citations.",
            json!({ "action": { "type": "string", "enum": ["save_all", "git_checkpoint", "refresh_citations"] }, "message": { "type": "string" } }),
            &["action"],
        ),
        tool("editor_open", "Open a file or folder in the editor.", json!({ "path": { "type": "string" } }), &["path"]),
    ]
}

fn text(text: impl Into<String>, error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text.into() }], "isError": error })
}

fn call(name: &str, arguments: Value) -> Value {
    let wait = arguments.get("wait_ms").cloned().unwrap_or(json!(0));
    let mut command = match name {
        "editor_launch" => return launch(&arguments),
        "editor_log" => return log(arguments.get("lines").and_then(Value::as_u64).unwrap_or(80) as usize),
        "editor_quit" => return quit(),
        "editor_state" => json!({ "cmd": "state" }),
        "editor_type" => json!({ "cmd": "type", "text": arguments.get("text") }),
        "editor_keys" => json!({ "cmd": "keys", "keys": arguments.get("keys") }),
        "editor_action" => json!({ "cmd": "action", "name": arguments.get("name"), "data": arguments.get("data") }),
        "editor_actions" => json!({ "cmd": "actions" }),
        "editor_click" => json!({ "cmd": "click", "x": arguments.get("x"), "y": arguments.get("y"), "button": arguments.get("button"), "count": arguments.get("count"), "cmd_key": arguments.get("cmd_key") }),
        "editor_hover" => json!({ "cmd": "move", "x": arguments.get("x"), "y": arguments.get("y") }),
        "editor_screenshot" => {
            let path = std::env::temp_dir().join(format!("editor-screenshot-{}.png", std::process::id()));
            json!({ "cmd": "screenshot", "path": path.to_string_lossy() })
        }
        "editor_open" => json!({ "cmd": "open", "path": arguments.get("path") }),
        "workspace_map" => json!({ "cmd": "map", "detail": arguments.get("detail") }),
        "read_unit" => json!({ "cmd": "read", "target": arguments.get("target"), "max_chars": arguments.get("max_chars") }),
        "cite_search" => json!({ "cmd": "cite", "query": arguments.get("query"), "limit": arguments.get("limit") }),
        "review_list" => json!({ "cmd": "review", "status": arguments.get("status"), "limit": arguments.get("limit") }),
        "review_context" => json!({ "cmd": "review_context", "id": arguments.get("id") }),
        "source_info" => json!({ "cmd": "source_info", "key": arguments.get("key") }),
        "source_text" => json!({ "cmd": "source_text", "key": arguments.get("key"), "query": arguments.get("query"), "around": arguments.get("around") }),
        // Each source may take the add-on 3 s per question: a longer read timeout.
        "check_claims" => json!({ "cmd": "claims", "claims": arguments.get("claims"), "wait_seconds": 250 }),
        "similarity_check" => json!({ "cmd": "similar", "text": arguments.get("text"), "target": arguments.get("target"), "exclude": arguments.get("exclude"), "wait_seconds": 150 }),
        "source_search" => json!({ "cmd": "source_search", "query": arguments.get("query"), "limit": arguments.get("limit") }),
        "build_diagnostics" => json!({ "cmd": "diag" }),
        "build_and_diagnose" => json!({ "cmd": "build", "wait_seconds": arguments.get("wait_seconds") }),
        "ui_navigate" => json!({ "cmd": "navigate", "target": arguments.get("target"), "show_pdf": arguments.get("show_pdf") }),
        "project_action" => json!({ "cmd": "project", "cmd_name": arguments.get("action").or_else(|| arguments.get("cmd")), "message": arguments.get("message") }),
        "find_text" => json!({ "cmd": "find", "query": arguments.get("query"), "limit": arguments.get("limit") }),
        "context_pack" => json!({ "cmd": "context", "query": arguments.get("query"), "budget_chars": arguments.get("budget_chars") }),
        "verify" => json!({ "cmd": "verify", "quotes": arguments.get("quotes"), "keys": arguments.get("keys"), "labels": arguments.get("labels"), "target": arguments.get("target") }),
        "paper_audit" => json!({ "cmd": "audit", "scope": arguments.get("scope"), "checks": arguments.get("checks"), "limit": arguments.get("limit"), "max_words": arguments.get("max_words") }),
        "patch_unit" => json!({ "cmd": "patch", "target": arguments.get("target"), "mode": arguments.get("mode"), "content": arguments.get("content"), "dry_run": arguments.get("dry_run"), "suggest": arguments.get("suggest"), "reason": arguments.get("reason"), "sources": arguments.get("sources"), "answers": arguments.get("answers") }),
        "agent_log" => json!({ "cmd": "log", "limit": arguments.get("limit"), "target": arguments.get("target") }),
        "pdf_inspect" => json!({ "cmd": "pdf", "page": arguments.get("page"), "mode": arguments.get("mode"), "max_chars": arguments.get("max_chars") }),
        other => return text(format!("unknown tool {other}"), true),
    };
    command["wait_ms"] = wait;
    match send(&command) {
        Err(error) => text(error, true),
        Ok(answer) => match answer.get("error") {
            Some(error) => text(error.as_str().unwrap_or("failed").to_string(), true),
            None => {
                let value = answer.get("ok").cloned().unwrap_or(Value::Null);
                if name == "editor_screenshot" || (name == "pdf_inspect" && value.get("path").is_some()) {
                    let path = value.get("path").and_then(Value::as_str).unwrap_or("");
                    return match std::fs::read(path) {
                        Ok(bytes) => json!({ "content": [
                            { "type": "image", "data": base64(&bytes), "mimeType": "image/png" },
                            { "type": "text", "text": value.to_string() },
                        ] }),
                        Err(error) => text(format!("cannot read the screenshot: {error}"), true),
                    };
                }
                // The reading tools answer in plain text already.
                if let Some(plain) = value.get("text").and_then(Value::as_str) {
                    return text(plain, false);
                }
                text(if value.is_null() { "done".to_string() } else { serde_json::to_string_pretty(&value).unwrap_or_default() }, false)
            }
        },
    }
}

/// The folder of an editor that `editor_launch` started with `isolated`,
/// remembered in a file until `editor_quit`.
fn isolated_home() -> Option<PathBuf> {
    std::fs::read_to_string(home_marker()).ok().map(|text| PathBuf::from(text.trim())).filter(|home| home.is_dir())
}

fn home_marker() -> PathBuf {
    std::env::temp_dir().join("editor-automation.home")
}

/// Where the editor writes `automation.json`, as `crates/app/src/storage.rs` decides.
fn data_dir() -> Option<PathBuf> {
    // `EDITOR_HOME` puts all of the editor's folders in one, as in `storage.rs`.
    if let Some(home) = std::env::var_os("EDITOR_HOME").map(PathBuf::from).or_else(isolated_home) {
        return Some(home.join("data"));
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return Some(home?.join("Library/Application Support/io.github.sudo-oliver.editor"));
    }
    if cfg!(windows) {
        return Some(std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| Some(home?.join("AppData\\Roaming")))?.join("Editor"));
    }
    Some(std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| Some(home?.join(".config")))?.join("editor"))
}

fn endpoint() -> Result<(u16, String, u32), String> {
    let file = data_dir().ok_or("no data folder")?.join("automation.json");
    let text = std::fs::read_to_string(&file).map_err(|_| "No editor with automation runs. Use editor_launch, or start a build with --features automation.".to_string())?;
    let value: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let port = value.get("port").and_then(Value::as_u64).ok_or("automation.json has no port")? as u16;
    let token = value.get("token").and_then(Value::as_str).ok_or("automation.json has no token")?.to_string();
    let pid = value.get("pid").and_then(Value::as_u64).unwrap_or(0) as u32;
    Ok((port, token, pid))
}

fn send(command: &Value) -> Result<Value, String> {
    let (port, token, _) = endpoint()?;
    let stream = TcpStream::connect(("127.0.0.1", port)).map_err(|_| "The editor does not answer: it quit or crashed. editor_log shows why; editor_launch starts it again.".to_string())?;
    stream.set_read_timeout(Some(Duration::from_secs(command.get("wait_seconds").and_then(Value::as_u64).map_or(30, |wait| wait.min(300) + 30)))).ok();
    let mut writer = stream.try_clone().map_err(|error| error.to_string())?;
    writeln!(writer, "{token}\n{command}").map_err(|error| error.to_string())?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).map_err(|error| error.to_string())?;
    serde_json::from_str(&line).map_err(|error| format!("bad answer: {error}"))
}

/// Where the output of an editor that editor_launch started goes.
fn log_path() -> PathBuf {
    std::env::temp_dir().join("editor-automation.log")
}

fn repo() -> Option<PathBuf> {
    std::env::current_exe().ok()?.ancestors().find(|dir| dir.join("crates/app").is_dir()).map(PathBuf::from)
}

fn launch(arguments: &Value) -> Value {
    if arguments.get("build").and_then(Value::as_bool).unwrap_or(false) {
        let Some(repo) = repo() else {
            return text("This tool does not live in the editor's repo, so it cannot build it.", true);
        };
        let output = Command::new("cargo").args(["build", "-p", "app", "--features", "addons,automation"]).current_dir(&repo).stdin(Stdio::null()).output();
        match output {
            Ok(output) if output.status.success() => {}
            Ok(output) => {
                let errors = String::from_utf8_lossy(&output.stderr);
                let tail: Vec<&str> = errors.lines().rev().take(60).collect();
                return text(format!("The build failed:\n{}", tail.into_iter().rev().collect::<Vec<_>>().join("\n")), true);
            }
            Err(error) => return text(format!("cannot run cargo: {error}"), true),
        }
    }
    let binary = arguments.get("binary").and_then(Value::as_str).map(PathBuf::from).or_else(|| Some(repo()?.join("target/debug").join(if cfg!(windows) { "editor.exe" } else { "editor" })));
    let Some(binary) = binary.filter(|binary| binary.exists()) else {
        return text("No editor program. Use editor_launch with build: true, or run: cargo build -p app --features addons,automation", true);
    };
    let before = endpoint().map(|(port, ..)| port).ok();
    let log = match std::fs::File::create(log_path()) {
        Ok(file) => file,
        Err(error) => return text(format!("cannot write the log {}: {error}", log_path().display()), true),
    };
    let mut command = Command::new(&binary);
    // Its own settings and data, so that a test never touches the user's, and
    // the installed Editor can keep running.
    if arguments.get("isolated").and_then(Value::as_bool).unwrap_or(true) {
        let home = std::env::temp_dir().join(format!("editor-automation-home-{}", std::process::id()));
        std::fs::create_dir_all(home.join("data")).ok();
        // Settings on disk mean an editor that ran before: no setup, and a
        // project given here opens at once. `setup: true` starts fresh.
        let settings = home.join("data").join("settings.toml");
        if arguments.get("setup").and_then(Value::as_bool).unwrap_or(false) {
            std::fs::remove_dir_all(&home).ok();
            std::fs::create_dir_all(&home).ok();
        } else if !settings.exists() {
            std::fs::write(&settings, "").ok();
        }
        std::fs::write(home_marker(), home.to_string_lossy().as_bytes()).ok();
        command.env("EDITOR_HOME", &home);
    } else {
        std::fs::remove_file(home_marker()).ok();
    }
    if let Some(project) = arguments.get("project").and_then(Value::as_str) {
        command.arg(project);
    }
    command.env("RUST_BACKTRACE", "1").stdin(Stdio::null()).stdout(log.try_clone().map(Stdio::from).unwrap_or(Stdio::null())).stderr(Stdio::from(log));
    // Its own process group, so that the editor outlives whatever started this server.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    // No console window, and on its own as well.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000 | 0x0000_0200);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => return text(format!("cannot start {}: {error}", binary.display()), true),
    };
    // Wait for the new editor to write its port and answer.
    for _ in 0..150 {
        std::thread::sleep(Duration::from_millis(200));
        if let Ok(Some(status)) = child.try_wait() {
            return text(format!("The editor ended at once ({status}). Another Editor may run and got the project; quit it. Log:\n{}", tail(&read_log(), 30)), true);
        }
        if let Ok((port, ..)) = endpoint()
            && Some(port) != before
            && send(&json!({ "cmd": "state" })).is_ok()
        {
            return text(format!("The editor runs and listens on port {port}. Its log: {}", log_path().display()), false);
        }
    }
    text("The editor started but did not listen within 30 s. Was it built with --features automation?", true)
}

fn read_log() -> String {
    std::fs::read(log_path()).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default()
}

fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// The panic first, with the frames in this repo, then the end of the log.
fn log(lines: usize) -> Value {
    let log = read_log();
    if log.is_empty() {
        return text(format!("The log {} is empty or missing. Only editors that editor_launch started write it.", log_path().display()), false);
    }
    let mut out = String::new();
    if let Some(start) = log.find("panicked at") {
        let panic = &log[log[..start].rfind('\n').map_or(0, |at| at + 1)..];
        let mut lines = panic.lines();
        out.push_str("CRASH\n");
        out.extend(lines.by_ref().take(2).map(|line| format!("{line}\n")));
        let mut frames = Vec::new();
        let mut previous = "";
        for line in panic.lines() {
            if line.contains("./crates/") || line.contains("/crates/app/") || line.contains("/crates/citations/") || line.contains("/crates/editor_core/") {
                frames.push(format!("{}  {}", previous.trim(), line.trim()));
            }
            previous = line;
        }
        out.push_str("Frames in this repo:\n");
        out.push_str(&frames.join("\n"));
        out.push_str("\n\n");
    }
    out.push_str(&tail(&log, lines));
    text(out, false)
}

fn quit() -> Value {
    let Ok((.., pid)) = endpoint() else {
        return text("No editor with automation runs.", false);
    };
    let name = send(&json!({ "cmd": "actions" }))
        .ok()
        .and_then(|answer| answer.get("ok")?.as_array()?.iter().filter_map(Value::as_str).find(|name| name.ends_with("::Quit")).map(str::to_string))
        .unwrap_or_else(|| "workspace::Quit".to_string());
    // The editor may end before it answers.
    send(&json!({ "cmd": "action", "name": name })).ok();
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        if TcpStream::connect(("127.0.0.1", endpoint().map(|(port, ..)| port).unwrap_or(0))).is_err() {
            std::fs::remove_file(home_marker()).ok();
            return text(format!("The editor (process {pid}) quit."), false);
        }
    }
    text("The editor did not quit within 5 s. Unsaved changes may ask first: see editor_screenshot.", true)
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let number = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for index in 0..4 {
            if index <= chunk.len() {
                out.push(TABLE[(number >> (18 - 6 * index) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_pads() {
        assert_eq!(super::base64(b"Man"), "TWFu");
        assert_eq!(super::base64(b"Ma"), "TWE=");
        assert_eq!(super::base64(b"M"), "TQ==");
    }
}
