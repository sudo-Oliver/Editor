//! What an agent such as `tools/editor-mcp` asks of the editor, behind the
//! cargo feature `agent`: the map of the project, a section, a source from
//! the bibliography, the build's errors (`agent.rs`). The feature
//! `automation`, which no release has, adds what a person at the window
//! does: types, presses keys, runs actions, clicks and takes screenshots.
//!
//! The editor listens on 127.0.0.1 at a port it picks and writes the port and
//! a token to `automation.json` in its data folder, readable by this user
//! only. A connection sends the token as its first line, then one JSON
//! command per line, and gets one JSON answer per line.

use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::{
        OnceLock, mpsc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime},
};

use gpui::{App, AsyncApp, Context, Window, WindowHandle};
use serde_json::{Value, json};

use super::Workspace;

type Command = (Value, mpsc::Sender<Value>);

/// What listens, once, for as long as the editor runs.
struct Bridge {
    port: u16,
    token: String,
    /// Settings > "Let AI tools work on this project". While off, the port
    /// answers nothing and `automation.json` is gone.
    enabled: AtomicBool,
}

static BRIDGE: OnceLock<Bridge> = OnceLock::new();

/// Brings the bridge in line with the setting: on writes `automation.json`
/// (and listens, the first time), off removes it and refuses every command.
/// A build with the feature `automation` is always on.
pub(crate) fn apply(window: WindowHandle<Workspace>, on: bool, cx: &mut App) {
    let on = on || cfg!(feature = "automation");
    let Some(file) = crate::storage::data_dir().map(|dir| dir.join("automation.json")) else {
        return;
    };
    if !on {
        if let Some(bridge) = BRIDGE.get() {
            bridge.enabled.store(false, Ordering::SeqCst);
        }
        std::fs::remove_file(&file).ok();
        return;
    }
    let Some(bridge) = BRIDGE.get().or_else(|| listen(window, cx)) else {
        return;
    };
    bridge.enabled.store(true, Ordering::SeqCst);
    write_private(&file, &json!({ "port": bridge.port, "token": bridge.token, "pid": std::process::id() }).to_string()).ok();
}

/// Starts listening, unless the port cannot be had.
fn listen(window: WindowHandle<Workspace>, cx: &mut App) -> Option<&'static Bridge> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
    let port = listener.local_addr().ok()?.port();
    BRIDGE.set(Bridge { port, token: token(), enabled: AtomicBool::new(false) }).ok()?;
    let bridge = BRIDGE.get()?;
    let (commands, mut incoming) = tokio::sync::mpsc::unbounded_channel::<Command>();
    std::thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let Some(slot) = Slot::take() else {
                let mut stream = stream;
                writeln!(stream, "{}", json!({ "error": "too many connections" })).ok();
                continue;
            };
            let commands = commands.clone();
            std::thread::spawn(move || {
                let _slot = slot;
                serve(stream, bridge, &commands)
            });
        }
    });
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some((command, reply)) = incoming.recv().await {
            let name = command.get("cmd").and_then(Value::as_str).unwrap_or("");
            // Reading commands change nothing and need no frame: no waiting
            // for one either.
            let reading = is_reading(name);
            let wait = if reading { 0 } else { command.get("wait_ms").and_then(Value::as_u64).unwrap_or(0).min(10_000) };
            if wait > 0 {
                cx.background_executor().timer(Duration::from_millis(wait)).await;
            }
            // Input goes to the window as a person's would, outside any update
            // of the workspace, which its handlers update themselves.
            // A window behind others may not draw by itself, and focus and
            // hit areas only change with a frame: draw one before and after.
            let any = gpui::AnyWindowHandle::from(window);
            if !reading {
                any.update(cx, |_, window, cx| window.draw(cx).clear(cx)).ok();
            }
            let answer = match command.get("cmd").and_then(Value::as_str) {
                Some("build") => super::agent_nav::build(window, &command, cx).await,
                Some("state" | "open" | "map" | "read" | "cite" | "diag" | "patch" | "find" | "context" | "verify" | "navigate" | "project" | "log" | "review" | "review_context" | "audit") => window.update(cx, |workspace, window, cx| workspace.automate(&command, window, cx)),
                Some("pdf") => match window.update(cx, |workspace, _, _| workspace.agent_pdf_path()) {
                    Ok(pdf) => Ok(super::agent_pdf::answer(pdf, &command, cx).await),
                    Err(error) => Err(error),
                },
                Some("source_info" | "source_search") => super::agent_sources::answer(window, &command, cx).await,
                Some("source_text") => super::agent_sources::answer_text(window, &command, cx).await,
                Some("claims" | "similar") => super::agent_ground::answer(window, &command, cx).await,
                _ => any.update(cx, |_, window, cx| input(&command, window, cx)),
            }
            .map_err(|error| error.to_string())
            .and_then(|result| result);
            if !reading {
                any.update(cx, |_, window, cx| window.draw(cx).clear(cx)).ok();
            }
            reply.send(match answer {
                Ok(value) => json!({ "ok": value }),
                Err(error) => json!({ "error": error }),
            })
            .ok();
        }
    })
    .detach();
    Some(bridge)
}

/// Commands that only read the project: no frame before or after, no
/// `wait_ms`. `state` is not one of them, it reads what a frame laid out.
fn is_reading(cmd: &str) -> bool {
    matches!(cmd, "map" | "read" | "cite" | "diag" | "find" | "context" | "verify" | "pdf" | "audit" | "log" | "review" | "review_context")
}

/// Open connections at once, and how long one may take to send its token.
const MAX_CONNECTIONS: usize = 8;
const AUTH_TIMEOUT: Duration = Duration::from_secs(5);
static OPEN: AtomicUsize = AtomicUsize::new(0);

/// Counts a connection while it lives.
struct Slot;

impl Slot {
    fn take() -> Option<Slot> {
        take_slot(&OPEN, MAX_CONNECTIONS).then_some(Slot)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        OPEN.fetch_sub(1, Ordering::SeqCst);
    }
}

fn take_slot(open: &AtomicUsize, max: usize) -> bool {
    open.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |count| (count < max).then_some(count + 1)).is_ok()
}

/// A command is a few lines of JSON; more than this is not one.
const LINE_BYTES: u64 = 4 * 1024 * 1024;

fn serve(stream: TcpStream, bridge: &Bridge, commands: &tokio::sync::mpsc::UnboundedSender<Command>) {
    use std::io::Read;
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    // A connection that sends no token is dropped.
    stream.set_read_timeout(Some(AUTH_TIMEOUT)).ok();
    let mut reader = BufReader::new(stream);
    let next = |reader: &mut BufReader<TcpStream>| -> Option<String> {
        let mut line = String::new();
        let read = reader.by_ref().take(LINE_BYTES).read_line(&mut line).ok()?;
        (read > 0 && line.ends_with('\n')).then(|| line.trim_end().to_string())
    };
    if !next(&mut reader).is_some_and(|first| same(first.trim(), &bridge.token)) {
        // Guessing gets no faster than this.
        std::thread::sleep(Duration::from_millis(500));
        writeln!(writer, "{}", json!({ "error": "wrong token" })).ok();
        return;
    }
    reader.get_ref().set_read_timeout(None).ok();
    while let Some(line) = next(&mut reader) {
        if !bridge.enabled.load(Ordering::SeqCst) {
            writeln!(writer, "{}", json!({ "error": "Turned off in the editor's Settings." })).ok();
            return;
        }
        let answer = match serde_json::from_str::<Value>(&line) {
            Ok(command) => {
                let (reply, answer) = mpsc::channel();
                if commands.send((command, reply)).is_err() {
                    return;
                }
                answer.recv().unwrap_or_else(|_| json!({ "error": "the editor closed" }))
            }
            Err(error) => json!({ "error": format!("not JSON: {error}") }),
        };
        if writeln!(writer, "{answer}").is_err() {
            return;
        }
    }
}

/// Hard to guess for other users of the computer, who cannot read the file:
/// 128 bits from the system's random source.
fn token() -> String {
    let mut bytes = [0u8; 16];
    #[cfg(unix)]
    let filled = std::fs::File::open("/dev/urandom").and_then(|mut file| std::io::Read::read_exact(&mut file, &mut bytes)).is_ok();
    // The system's preferred generator, as `getrandom` uses on Windows.
    #[cfg(windows)]
    let filled = unsafe {
        windows_sys::Win32::Security::Cryptography::BCryptGenRandom(
            std::ptr::null_mut(),
            bytes.as_mut_ptr(),
            bytes.len() as u32,
            windows_sys::Win32::Security::Cryptography::BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    } == 0;
    #[cfg(not(any(unix, windows)))]
    let filled = false;
    if !filled {
        // Each `RandomState` starts from keys the system picked at random.
        use std::hash::{BuildHasher, Hasher};
        for chunk in bytes.chunks_mut(8) {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_u128(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |time| time.as_nanos()));
            chunk.copy_from_slice(&hasher.finish().to_le_bytes());
        }
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Without a way out at the first difference.
fn same(left: &str, right: &str) -> bool {
    left.len() == right.len() && left.bytes().zip(right.bytes()).fold(0u8, |difference, (a, b)| difference | (a ^ b)) == 0
}

/// The file that tells where to connect goes with the editor.
pub(crate) fn forget() {
    if let Some(file) = crate::storage::data_dir().map(|dir| dir.join("automation.json")) {
        std::fs::remove_file(file).ok();
    }
}

fn write_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(text.as_bytes())
}

fn field<'a>(command: &'a Value, name: &str) -> Result<&'a str, String> {
    command.get(name).and_then(Value::as_str).ok_or_else(|| format!("`{name}` is missing"))
}

#[cfg(feature = "automation")]
mod keys {
    use gpui::{App, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Window, point, px};
    use serde_json::{Value, json};

    use super::field;

    fn text_keystroke(ch: char) -> Keystroke {
        let key = match ch {
            '\n' => return Keystroke::parse("enter").expect("enter parses"),
            '\t' => return Keystroke::parse("tab").expect("tab parses"),
            ' ' => "space".to_string(),
            ch => ch.to_lowercase().to_string(),
        };
        Keystroke { modifiers: Modifiers { shift: ch.is_uppercase(), ..Modifiers::default() }, key, key_char: Some(ch.to_string()) }
    }

    pub(super) fn input(command: &Value, window: &mut Window, cx: &mut App) -> Result<Value, String> {

        let number = |name: &str| command.get(name).and_then(Value::as_f64).ok_or_else(|| format!("`{name}` is missing"));
        match command.get("cmd").and_then(Value::as_str).unwrap_or("") {
            "type" => {
                for ch in field(command, "text")?.chars() {
                    window.dispatch_keystroke(text_keystroke(ch), cx);
                }
                Ok(Value::Null)
            }
            "keys" => {
                for keys in field(command, "keys")?.split_whitespace() {
                    let keystroke = Keystroke::parse_with_os(keys, cx.platform_info().os).map_err(|error| format!("{keys}: {error}"))?;
                    window.dispatch_keystroke(keystroke, cx);
                }
                Ok(Value::Null)
            }
            "action" => {
                let action = cx.build_action(field(command, "name")?, command.get("data").cloned()).map_err(|error| error.to_string())?;
                window.dispatch_action(action, cx);
                Ok(Value::Null)
            }
            "actions" => Ok(json!(cx.all_action_names())),
            "click" => {
                let position = point(px(number("x")? as f32), px(number("y")? as f32));
                let button = match command.get("button").and_then(Value::as_str) {
                    Some("right") => MouseButton::Right,
                    _ => MouseButton::Left,
                };
                let click_count = command.get("count").and_then(Value::as_u64).unwrap_or(1) as usize;
                // Cmd on the Mac, Ctrl elsewhere, as `secondary` reads it.
                let secondary = command.get("cmd_key").and_then(Value::as_bool).unwrap_or(false);
                let modifiers = Modifiers { platform: secondary && cfg!(target_os = "macos"), control: secondary && !cfg!(target_os = "macos"), ..Modifiers::default() };
                window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers }), cx);
                window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button, position, modifiers, click_count, first_mouse: false }), cx);
                window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count }), cx);
                Ok(Value::Null)
            }
            "move" => {
                let position = point(px(number("x")? as f32), px(number("y")? as f32));
                window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers: Modifiers::default() }), cx);
                Ok(Value::Null)
            }
            "screenshot" => {
                let path = field(command, "path")?;
                let image = window.render_to_image().map_err(|error| error.to_string())?;
                image.save(path).map_err(|error| error.to_string())?;
                Ok(json!({ "path": path, "width": image.width(), "height": image.height(), "scale": window.scale_factor() }))
            }
            other => Err(format!("unknown command `{other}`; known: state, type, keys, action, actions, click, move, screenshot, open")),
        }
    }
}

#[cfg(feature = "automation")]
use keys::input;

#[cfg(not(feature = "automation"))]
fn input(_: &Value, _: &mut Window, _: &mut App) -> Result<Value, String> {
    Err("typing, clicking and screenshots need a build with the feature `automation`".to_string())
}

impl Workspace {
    fn automate(&mut self, command: &Value, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, String> {
        match command.get("cmd").and_then(Value::as_str).unwrap_or("") {
            // Whole buffers and any path: for a person's test rig, not for the setting.
            "state" if cfg!(feature = "automation") => Ok(self.automation_state(window, cx)),
            "open" if cfg!(feature = "automation") => {
                self.open_path(field(command, "path")?.into(), window, cx);
                Ok(Value::Null)
            }
            "map" => self.agent_map(command, cx),
            "read" => self.agent_read(command, cx),
            "cite" => self.agent_cite(command),
            "diag" => Ok(self.agent_diagnostics()),
            "patch" => self.agent_patch(command, cx),
            "log" => self.agent_log(command),
            "find" => self.agent_find(command, cx),
            "context" => self.agent_context(command, cx),
            "verify" => self.agent_verify(command, cx),
            "audit" => self.agent_audit(command, cx),
            #[cfg(feature = "collab")]
            "review" => self.agent_review(command, false, cx),
            #[cfg(feature = "collab")]
            "review_context" => self.agent_review(command, true, cx),
            #[cfg(not(feature = "collab"))]
            "review" | "review_context" => Err("this build has no review (feature `collab`)".to_string()),
            "navigate" => self.agent_navigate(command, cx),
            "project" => self.agent_project_action(command, cx),
            other => Err(format!("unknown command `{other}`")),
        }
    }

    fn automation_state(&self, window: &Window, cx: &App) -> Value {
        let active = self.active_view().map(|view| {
            let view = view.read(cx);
            let (line, column) = view.cursor_position();
            let text = view.state.buffer().to_string();
            json!({
                "path": view.path.as_deref().map(|path| path.display().to_string()),
                "line": line,
                "column": column,
                "dirty": view.state.is_dirty(),
                "read_only": view.state.is_read_only(),
                "text": text.chars().take(200_000).collect::<String>(),
            })
        });
        let picker = self.picker.as_ref().map(|picker| {
            json!({
                "kind": format!("{:?}", picker.kind),
                "query": picker.query,
                "selected": picker.selected,
                "items": picker.items.iter().take(40).map(|item| json!({ "label": item.label, "summary": item.summary, "detail": item.detail })).collect::<Vec<_>>(),
            })
        });
        let size = window.viewport_size();
        json!({
            "root": self.root.as_deref().map(|root| root.display().to_string()),
            "active": active,
            "documents": self.documents.iter().filter_map(|document| document.view.read(cx).path.as_deref().map(|path| path.display().to_string())).collect::<Vec<_>>(),
            "picker": picker,
            "status": self.status.as_ref().map(ToString::to_string),
            // A dialog takes the keys, so an agent needs to know of it.
            "dialog": self.dialog.map(|dialog| match dialog {
                super::Dialog::Settings(_) => "settings",
                super::Dialog::Shortcuts => "shortcuts",
                super::Dialog::WordCount => "word count",
                #[cfg(feature = "collab")]
                super::Dialog::JoinSession => "join session",
                super::Dialog::GitSignIn => "git sign-in",
                super::Dialog::CommitDiff => "commit",
                super::Dialog::ReportProblem => "report a problem",
            }),
            "building": self.building,
            "addon_panels": self.addon_panels.iter().map(|entry| entry.panel.read(cx).add_on.manifest.id.clone()).collect::<Vec<_>>(),
            "window": { "width": f32::from(size.width), "height": f32::from(size.height), "scale": window.scale_factor() },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_long_and_never_the_same_twice() {
        let (one, two) = (token(), token());
        assert_eq!((one.len(), one.chars().all(|ch| ch.is_ascii_hexdigit())), (32, true));
        assert_ne!(one, two);
    }

    #[test]
    fn only_reading_commands_skip_frames() {
        for name in ["map", "read", "cite", "diag", "find", "context", "verify", "pdf", "review", "review_context"] {
            assert!(is_reading(name), "{name}");
        }
        for name in ["patch", "navigate", "project", "state", "open", "type", "click", "build", ""] {
            assert!(!is_reading(name), "{name}");
        }
    }

    #[test]
    fn connections_are_limited() {
        let open = AtomicUsize::new(0);
        assert!((0..3).all(|_| take_slot(&open, 3)));
        assert!(!take_slot(&open, 3));
        open.fetch_sub(1, Ordering::SeqCst);
        assert!(take_slot(&open, 3));
    }

    #[test]
    fn tokens_compare_whole() {
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("abc", "ab") && !same("", "a"));
    }
}
