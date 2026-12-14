//! What an agent does besides reading: build and wait for the errors, take
//! the editor (and the PDF) to a place, and a few safe project actions. Part
//! of the feature `agent`. Nothing here runs unless the agent asks.

use std::time::{Duration, Instant};

use gpui::{App, AsyncApp, Context, WindowHandle};
use serde_json::{Value, json};

use super::Workspace;

/// How often a waiting build is looked at. Only while one runs.
const POLL: Duration = Duration::from_millis(150);

/// Starts the build and answers when it ends, without holding the window.
pub(super) async fn build(window: WindowHandle<Workspace>, command: &Value, cx: &mut AsyncApp) -> gpui::Result<Result<Value, String>> {
    let wait = Duration::from_secs(command.get("wait_seconds").and_then(Value::as_u64).unwrap_or(60).clamp(1, 300));
    let started = Instant::now();
    let begun = window.update(cx, |workspace, _, cx| workspace.agent_start_build(cx))?;
    if let Err(reason) = begun {
        return Ok(Err(reason));
    }
    loop {
        let building = window.read_with(cx, |workspace, _| workspace.building)?;
        if !building {
            break;
        }
        if started.elapsed() >= wait {
            return Ok(Ok(json!({ "text": format!("still building after {} s; build_diagnostics later", wait.as_secs()) })));
        }
        cx.background_executor().timer(POLL).await;
    }
    let millis = started.elapsed().as_millis();
    Ok(window.read_with(cx, |workspace, cx| Ok(workspace.agent_build_answer(millis, cx)))?)
}

impl Workspace {
    fn agent_start_build(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        self.root.as_ref().ok_or("No project is open.")?;
        self.recompile(cx);
        if self.building {
            return Ok(());
        }
        Err(self.status.as_ref().map_or_else(|| "The build did not start.".to_string(), ToString::to_string))
    }

    /// `OK (<ms>, <pages>p)` and the warnings, or the errors one per line.
    fn agent_build_answer(&self, millis: u128, cx: &App) -> Value {
        if !self.last_build_succeeded {
            return self.agent_diagnostics();
        }
        let warnings = self.diagnostics.len();
        let mut out = format!("OK ({millis} ms, {}p)", self.pdf.read(cx).page_count());
        if warnings > 0 {
            out.push_str(&format!(", {warnings} warnings\n"));
            out.push_str(self.agent_diagnostics()["text"].as_str().unwrap_or(""));
        }
        json!({ "text": out })
    }

    /// Opens the unit's file, puts the cursor on its first line, and with
    /// `show_pdf` takes the PDF there by SyncTeX.
    pub(super) fn agent_navigate(&mut self, command: &Value, cx: &mut Context<Self>) -> Result<Value, String> {
        let target = command.get("target").and_then(Value::as_str).ok_or("`target` is missing")?.trim();
        let (kind, rest) = target.split_once(':').ok_or("`target` is `sec:<file>#<title>`, `lines:<file>:<from>-<to>` or `file:<path>`.")?;
        let (path, line) = match kind {
            "sec" => {
                let (path, _, section) = self.agent_section(rest, cx)?;
                (path, section.start + 1)
            }
            "lines" => {
                let (file, range) = rest.rsplit_once(':').ok_or("`lines:<file>:<from>-<to>`")?;
                let from = range.split('-').next().unwrap_or("").trim().parse::<usize>().ok().filter(|line| *line > 0).ok_or("from is a line number from 1")?;
                (self.agent_path(file)?, from)
            }
            "file" => (self.agent_path(rest)?, 1),
            other => return Err(format!("Cannot go to `{other}`; known: sec, lines, file.")),
        };
        let relative = self.relative_to_project(&path);
        self.addon_reveal(&relative, Some(line), Some(1), cx)?;
        let mut answer = format!("at {relative}:{line}");
        if command.get("show_pdf").and_then(Value::as_bool).unwrap_or(false) {
            if let Some(reason) = self.synctex_unavailable_reason() {
                answer.push_str(&format!("; PDF not moved: {reason}"));
            } else {
                self.forward_search(line - 1, false, cx);
                answer.push_str(", PDF follows");
            }
        }
        Ok(json!({ "text": answer }))
    }

    /// A short list of safe actions. No deleting, pushing or network.
    pub(super) fn agent_project_action(&mut self, command: &Value, cx: &mut Context<Self>) -> Result<Value, String> {
        const ALLOWED: &str = "save_all, git_checkpoint, refresh_citations";
        let text = match command.get("cmd_name").and_then(Value::as_str).unwrap_or("") {
            "save_all" => {
                if self.save_all(cx) { "saved" } else { "saved what could be; a file waits for a decision in the editor" }.to_string()
            }
            "git_checkpoint" => {
                let message = command.get("message").and_then(Value::as_str).map(str::trim).filter(|message| !message.is_empty()).ok_or("`message` is missing")?.to_string();
                if !self.save_all(cx) {
                    return Err("A file could not be saved; it waits for a decision in the editor. Nothing committed.".to_string());
                }
                self.git_panel.update(cx, |panel, cx| panel.checkpoint(message, cx))?;
                "checkpoint commit started".to_string()
            }
            "refresh_citations" => {
                self.schedule_citations(cx);
                "citations refresh scheduled".to_string()
            }
            "" => return Err(format!("`action` is missing; one of: {ALLOWED}.")),
            other => return Err(format!("`{other}` is not allowed; allowed: {ALLOWED}.")),
        };
        Ok(json!({ "text": text }))
    }
}
