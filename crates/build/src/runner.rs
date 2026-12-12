use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex as StdMutex},
    time::{Duration, Instant, SystemTime},
};

use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader},
    process::Command,
    runtime::Handle,
    sync::{Mutex, mpsc, oneshot},
};

use crate::{
    blg,
    process::{self, Group},
    config::Engine,
    explain, fontmap,
    frame::{self, FramePreview},
    parse::{self, Diagnostic, Severity},
    preamble::{self, Preamble, State},
    slidev, tidy,
    tools::{child_env, find_tool},
};

/// Where a build writes: in the main file's folder, or in the project for Typst.
pub const OUTPUT_DIRECTORY: &str = ".build";
const MAX_LATEX_RUNS: usize = 3;
/// zlib's own default. pdfTeX's 9 spends a quarter of a build on compressing the
/// PDF and its images, for a file only about 4% smaller.
const PDF_COMPRESSION: &str = "\\pdfcompresslevel=6 \\input mylatex.ltx";
const KILL_GRACE: Duration = Duration::from_millis(500);
/// How long the pipes may stay open after the compiler has ended.
const DRAIN_GRACE: Duration = Duration::from_secs(2);
const RUN_TIME_LIMIT: Duration = Duration::from_secs(15 * 60);
const EVENT_CAPACITY: usize = 1024;
const MAX_LINE_BYTES: u64 = 64 * 1024;
const OUTPUT_TAIL_BYTES: usize = 1024 * 1024;
/// latexmk knows BibTeX, Biber and makeindex, but a glossary or a nomenclature
/// only through rules that -norc leaves out. Without them both stay empty.
/// makeindex writes only below its working folder, which `.build` is not.
const LATEXMK_RULES: &str = "add_cus_dep('glo', 'gls', 0, 'editor_glossaries'); \
    add_cus_dep('acn', 'acr', 0, 'editor_glossaries'); \
    add_cus_dep('nlo', 'nls', 0, 'editor_nomenclature'); \
    sub editor_glossaries { my ($name, $path) = fileparse($_[0]); return system('makeglossaries', '-q', '-d', $path, $name); } \
    sub editor_nomenclature { my ($name, $path) = fileparse($_[0]); my $here = Cwd::getcwd(); chdir $path; \
    my $result = system('makeindex', '-q', '-s', 'nomencl.ist', '-o', \"$name.nls\", \"$name.nlo\"); chdir $here; return $result; }";
/// Files LaTeX carries between runs. A failed or stopped run can leave them
/// broken, and the next run then fails on them. The PDF is not in this list.
pub(crate) const LATEX_STATE_EXTENSIONS: &[&str] = &[
    "aux", "bbl", "bcf", "bcf-keys", "blg", "fdb_latexmk", "fls", "idx", "ilg", "ind", "lof", "log", "lot", "nav", "out",
    "run.xml", "snm", "toc", "vrb", "xdv",
];

#[derive(Clone, Debug)]
pub struct BuildRequest {
    pub root: PathBuf,
    pub main: PathBuf,
    pub engine: Engine,
    /// Discards LaTeX's state from earlier runs first.
    pub clean: bool,
    /// A line of the main file: a Beamer deck then builds only the frame that
    /// holds it, if it can. Counted from 0.
    pub frame: Option<usize>,
    /// Full paths of folders outside the project where LaTeX also looks.
    pub tex_folders: Vec<PathBuf>,
    /// The deck itself, its handout or its script. The main file stays as it is.
    pub variant: Variant,
}

/// What a build makes of the main file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Variant {
    /// The document as it is.
    #[default]
    Full,
    /// One page per slide without overlays, as `<main>-handout.pdf`.
    Handout,
    /// The lecture script from the same source: the text around the slides
    /// with the slides in it, as `<main>-script.pdf`.
    Script,
}

/// The job of a script is the main file's name with this after it.
pub(crate) const SCRIPT_SUFFIX: &str = "-script";

/// The file that builds a Beamer deck as an article with `beamerarticle`:
/// whatever class and options the deck names, it gets `article`.
pub fn script_source(main_name: &str) -> String {
    format!(
        "\\let\\EditorDocumentclass\\documentclass\n\\renewcommand\\documentclass[2][]{{\\EditorDocumentclass{{article}}\\usepackage{{beamerarticle}}}}\n\\input{{{main_name}}}\n"
    )
}

/// The job of a handout is the main file's name with this after it.
pub(crate) const HANDOUT_SUFFIX: &str = "-handout";

/// The file that builds the handout: the class option first, then the deck.
pub fn handout_source(main_name: &str) -> String {
    format!("\\PassOptionsToClass{{handout}}{{beamer}}\n\\input{{{main_name}}}\n")
}

#[derive(Clone, Debug)]
pub struct BuildOutcome {
    pub success: bool,
    pub pdf: Option<PathBuf>,
    pub synctex: Option<PathBuf>,
    pub diagnostics: Vec<Diagnostic>,
    pub duration: Duration,
    /// The PDF of an earlier build, when this build produced none.
    pub last_good_pdf: Option<PathBuf>,
    /// Set when the PDF holds one frame of the deck rather than all of it.
    pub frame: Option<FramePreview>,
}

#[derive(Clone, Debug)]
pub enum BuildEvent {
    Started,
    Output(String),
    Finished(BuildOutcome),
    Cancelled,
}

/// Runs one build at a time. Starting a build cancels the running one.
pub struct BuildManager {
    runtime: Handle,
    serial: Arc<Mutex<()>>,
    cancel: StdMutex<Option<oneshot::Sender<()>>>,
    /// The running program and what it started.
    group: Arc<Running>,
}

type Running = StdMutex<Option<Arc<Group>>>;

impl Default for BuildManager {
    fn default() -> Self {
        Self::new()
    }
}

impl BuildManager {
    pub fn new() -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("the build runtime starts");
        let handle = runtime.handle().clone();
        std::thread::Builder::new()
            .name("build".into())
            .spawn(move || runtime.block_on(std::future::pending::<()>()))
            .expect("the build thread starts");
        Self {
            runtime: handle,
            serial: Arc::new(Mutex::new(())),
            cancel: StdMutex::new(None),
            group: Arc::new(StdMutex::new(None)),
        }
    }

    pub fn start(&self, request: BuildRequest) -> mpsc::Receiver<BuildEvent> {
        self.cancel();
        // A full channel makes the compiler wait, so that a runaway one cannot flood the app.
        let (events, receiver) = mpsc::channel(EVENT_CAPACITY);
        let (cancel, mut cancelled) = oneshot::channel();
        *self.cancel.lock().expect("the cancel lock is not poisoned") = Some(cancel);
        let serial = self.serial.clone();
        let group = self.group.clone();
        self.runtime.spawn(async move {
            let _guard = tokio::select! {
                guard = serial.lock() => guard,
                _ = &mut cancelled => {
                    events.send(BuildEvent::Cancelled).await.ok();
                    return;
                }
            };
            events.send(BuildEvent::Started).await.ok();
            let event = match build(&request, &events, &mut cancelled, &group).await {
                Some(outcome) => BuildEvent::Finished(outcome),
                None => BuildEvent::Cancelled,
            };
            events.send(event).await.ok();
        });
        receiver
    }

    pub fn cancel(&self) {
        let cancel = self.cancel.lock().expect("the cancel lock is not poisoned").take();
        if let Some(cancel) = cancel {
            cancel.send(()).ok();
        }
    }

    /// Ends the running program at once, because the app is about to exit and the
    /// build thread with it.
    pub fn shut_down(&self) {
        self.cancel();
        if let Some(group) = self.group.lock().expect("the group lock is not poisoned").take() {
            group.kill();
        }
    }
}

struct Invocation {
    tool: &'static str,
    /// The program, when it is not `tool` on the search path.
    program: Option<PathBuf>,
    args: Vec<String>,
    env: Vec<(&'static str, String)>,
}

struct RunResult {
    success: bool,
    stderr: String,
}

async fn build(
    request: &BuildRequest,
    events: &mpsc::Sender<BuildEvent>,
    cancelled: &mut oneshot::Receiver<()>,
    group: &Running,
) -> Option<BuildOutcome> {
    let started = Instant::now();
    let started_at = SystemTime::now();
    // Typst resolves imports against the project root, the others against the main file.
    let cwd = match request.engine {
        Engine::Typst => request.root.clone(),
        _ => request.main.parent().unwrap_or(&request.root).to_path_buf(),
    };
    let output_directory = cwd.join(OUTPUT_DIRECTORY);
    if let Err(error) = std::fs::create_dir_all(&output_directory) {
        return Some(failure(format!("Cannot create {}: {error}", output_directory.display()), started));
    }
    tidy::keep_out_of_backups(&output_directory);
    let mut stem = request.main.file_stem().map_or_else(|| "main".into(), |stem| stem.to_string_lossy().into_owned());
    tidy::remove_orphans(&cwd, &output_directory, &stem);
    let mut input = match request.engine {
        Engine::Typst => request.main.strip_prefix(&request.root).unwrap_or(&request.main),
        _ => Path::new(request.main.file_name().unwrap_or_default()),
    }
    .to_string_lossy()
    .into_owned();
    // A file of its own in the output folder sets the option and reads the deck.
    match request.variant {
        Variant::Full => {}
        Variant::Handout => {
            if !matches!(request.engine, Engine::PdfLatex | Engine::LuaLatex | Engine::Slidev | Engine::Typst) {
                return Some(failure("A handout needs Beamer slides built with pdfLaTeX or LuaLaTeX, Typst or Slidev slides.".to_string(), started));
            }
            stem = format!("{stem}{HANDOUT_SUFFIX}");
        }
        Variant::Script => {
            if !matches!(request.engine, Engine::PdfLatex | Engine::LuaLatex | Engine::Typst) {
                return Some(failure("A script needs Beamer slides built with pdfLaTeX or LuaLaTeX, or Typst.".to_string(), started));
            }
            stem = format!("{stem}{SCRIPT_SUFFIX}");
        }
    }
    // Slidev and Typst take the variant as an option, LaTeX gets a file of its own.
    if request.variant != Variant::Full && matches!(request.engine, Engine::PdfLatex | Engine::LuaLatex) {
        let source = output_directory.join(format!("{stem}.tex"));
        let text = if request.variant == Variant::Script { script_source(&input) } else { handout_source(&input) };
        if let Err(error) = std::fs::write(&source, text) {
            return Some(failure(format!("Cannot write {}: {error}", source.display()), started));
        }
        input = format!("{OUTPUT_DIRECTORY}/{stem}.tex");
    }

    let plain = invocation(request, &input, &stem, None, false, false);
    if plain.program.is_none() && find_tool(plain.tool).is_none() {
        let message = match request.engine {
            Engine::Slidev if find_tool("node").is_none() => slidev::NEEDS_NODE.to_string(),
            Engine::Slidev => slidev::NEEDS_INSTALL.to_string(),
            _ => format!("{} is not installed.", plain.tool),
        };
        return Some(failure(message, started));
    }
    if matches!(request.engine, Engine::PdfLatex | Engine::LuaLatex) {
        // `\include{dir/file}` writes its .aux below the output directory.
        mirror_directories(&cwd, &output_directory);
    }

    let is_latex = matches!(request.engine, Engine::PdfLatex | Engine::LuaLatex);
    // TeX fails on such a frame with a puzzle, or never ends for `lstlisting`.
    let fragile = if request.engine == Engine::Typst { Vec::new() } else { frame::fragile_problems(&request.main) };
    if !fragile.is_empty() {
        let pdf = output_directory.join(format!("{stem}.pdf"));
        return Some(BuildOutcome { last_good_pdf: pdf.is_file().then_some(pdf), diagnostics: fragile, ..failure(String::new(), started) });
    }
    // A frame alone needs the deck's last state, for its references and numbers.
    if let Some(line) = request.frame
        && request.variant == Variant::Full
        && is_latex
        && !request.clean
        && output_directory.join(format!("{stem}.aux")).is_file()
        && let Some(outcome) = build_frame(request, line, &cwd, &output_directory, events, cancelled, group).await?
    {
        return Some(outcome);
    }
    let log_path = output_directory.join(format!("{stem}.log"));
    let mut cleaned = request.clean;
    // Only pdfLaTeX uses a format, so after a switch to another LaTeX the old one is of no use.
    if request.clean || matches!(request.engine, Engine::LuaLatex | Engine::Tectonic) {
        preamble::remove_formats(&output_directory, None);
    }
    let mut format = if request.engine == Engine::PdfLatex && !request.clean && request.variant == Variant::Full {
        prepare_format(request, &cwd, &output_directory, &input, events, cancelled, group).await?
    } else {
        None
    };
    let mut format_dropped = None;
    let (run, mut diagnostics) = loop {
        if is_latex && cleaned {
            remove_latex_state(&output_directory);
        }
        let name = format.as_ref().map(Preamble::name);
        // LaTeX runs by itself, which spares latexmk's start and its checks on
        // every edit. latexmk takes over only for what LaTeX cannot do alone,
        // such as a bibliography or an index, and for a clean build.
        let font_map = request.engine == Engine::PdfLatex && fontmap::current(&output_directory).is_some();
        // The first build of a project goes to latexmk at once, since it may need
        // a bibliography, which a run of LaTeX alone would only find out.
        let first = !output_directory.join(format!("{stem}.aux")).is_file();
        let direct = invocation(request, &input, &stem, name.as_deref(), cleaned || first, font_map);
        let reruns_by_hand = direct.tool == "pdflatex" || direct.tool == "lualatex";
        let mut runs = 0;
        let mut map_grown = false;
        let mut run = loop {
            runs += 1;
            let run = run_process(&direct, &cwd, &request.tex_folders, events, cancelled, group).await?;
            let log = std::fs::read(&log_path).map(|log| String::from_utf8_lossy(&log).into_owned()).unwrap_or_default();
            // A font outside the project's map came out as a bitmap: the map
            // grows by its family, and LaTeX runs again once.
            if font_map && !map_grown && fontmap::missed_a_font(&log) {
                map_grown = true;
                if fontmap::update(&output_directory, &stem) {
                    continue;
                }
                fontmap::remove(&output_directory);
            }
            let rerun = reruns_by_hand && runs < MAX_LATEX_RUNS && log.contains("Rerun to get");
            if !rerun {
                break run;
            }
        };
        let mut by_latexmk = direct.tool == "latexmk";
        if reruns_by_hand && find_tool("latexmk").is_some() && needs_latexmk(&cwd, &output_directory, &stem) {
            // The full font map, since latexmk's runs would make bitmaps for a missing font.
            let full = invocation(request, &input, &stem, name.as_deref(), true, false);
            run = run_process(&full, &cwd, &request.tex_folders, events, cancelled, group).await?;
            by_latexmk = true;
        }
        if run.success && request.engine == Engine::PdfLatex && !font_map {
            fontmap::update(&output_directory, &stem);
        }
        let diagnostics = match request.engine {
            Engine::Typst => parse::parse_typst(&run.stderr, &cwd),
            Engine::Tectonic => parse::parse_tectonic(&run.stderr, &cwd),
            Engine::Pandoc => parse::parse_pandoc(&run.stderr, &cwd),
            Engine::Slidev => slidev::parse(&run.stderr, &request.main),
            Engine::PdfLatex | Engine::LuaLatex => {
                let log = std::fs::read(&log_path).unwrap_or_default();
                parse::parse_latex_log(&String::from_utf8_lossy(&log), &cwd)
            }
        };
        let mut diagnostics = diagnostics;
        // Slidev ends with 0 even when a slide failed to compile.
        if request.engine == Engine::Slidev && diagnostics.iter().any(|diagnostic| diagnostic.severity == Severity::Error) {
            run.success = false;
        }
        // latexmk fails when BibTeX complains, even when LaTeX made the whole
        // document. A fresh PDF and a log without errors mean it worked.
        if by_latexmk && !run.success && !diagnostics.iter().any(|diagnostic| diagnostic.severity == Severity::Error) && written_since(&output_directory.join(format!("{stem}.pdf")), started_at) {
            run.success = true;
            diagnostics.extend(bibliography_problems(&cwd, &output_directory, &stem, started_at));
        }
        if by_latexmk && run.success {
            remember_citations(&output_directory, &stem);
        }
        // An untested format could be what is wrong, and one normal run decides that.
        if let Some(used) = format.take_if(|used| {
            let log = std::fs::read_to_string(&log_path).ok();
            !run.success && (used.state() != State::Trusted || preamble::format_failed(log.as_deref()))
        }) {
            format_dropped = Some(used);
            continue;
        }
        // LaTeX reads its own files at \\begin and \\end{document}, so an earlier run
        // that left them broken shows up there. One run without them decides.
        let state_is_broken = diagnostics.iter().any(|diagnostic| {
            diagnostic.severity == Severity::Error
                && (diagnostic.file.as_deref().is_some_and(|file| file.starts_with(&output_directory))
                    || diagnostic.context.as_deref().is_some_and(|context| context.contains("{document}")))
        });
        if is_latex && !run.success && !cleaned && state_is_broken {
            cleaned = true;
            continue;
        }
        break (run, diagnostics);
    };
    if run.success {
        if let Some(format) = &format {
            format.mark_trusted();
        }
        if let Some(format) = &format_dropped {
            format.mark_unsuitable();
        }
    }
    if is_latex || request.engine == Engine::Tectonic {
        frame::mark_overflows(&mut diagnostics, &request.main);
    explain::locate(&mut diagnostics, &request.main);
    }
    if !run.success && !diagnostics.iter().any(|diagnostic| diagnostic.severity == Severity::Error) {
        // No error was parsed, so the first line of stderr is the best explanation.
        let message = failure_summary(&run.stderr);
        diagnostics.push(Diagnostic {
            file: None,
            line: None,
            column: None,
            severity: Severity::Error,
            message: message.to_string(),
            ..Default::default()
        });
    }

    // A failed LaTeX run can still leave a usable PDF. Only a fresh one counts.
    let pdf = output_directory.join(format!("{stem}.pdf"));
    let is_fresh = std::fs::metadata(&pdf)
        .and_then(|metadata| metadata.modified())
        .is_ok_and(|modified| modified >= started_at);
    let synctex = output_directory.join(format!("{stem}.synctex.gz"));
    let usable = pdf.is_file() && (run.success || is_fresh);
    Some(BuildOutcome {
        success: run.success,
        last_good_pdf: (pdf.is_file() && !usable).then(|| pdf.clone()),
        pdf: usable.then_some(pdf),
        synctex: (request.engine.has_synctex() && synctex.is_file()).then_some(synctex),
        diagnostics,
        duration: started.elapsed(),
        frame: None,
    })
}

/// What a frame build copies from the deck's last build: references, the
/// contents, the navigation and the bibliography.
const FRAME_STATE: &[&str] = &["aux", "toc", "nav", "snm", "out", "bbl"];

/// Builds the frame of the main file that holds `line`. `None` inside means
/// the whole deck must be built instead, and `None` outside a cancelled build.
async fn build_frame(
    request: &BuildRequest,
    line: usize,
    cwd: &Path,
    output_directory: &Path,
    events: &mpsc::Sender<BuildEvent>,
    cancelled: &mut oneshot::Receiver<()>,
    group: &Running,
) -> Option<Option<BuildOutcome>> {
    let started = Instant::now();
    let started_at = SystemTime::now();
    let stem = request.main.file_stem().map_or_else(|| "main".into(), |stem| stem.to_string_lossy().into_owned());
    let Ok(text) = std::fs::read_to_string(&request.main) else {
        return Some(None);
    };
    let Some(lines) = frame::frame_at(&text, line) else {
        return Some(None);
    };
    let Some(document) = frame::frame_document(&text, lines) else {
        return Some(None);
    };
    let job = format!("{stem}{}", frame::JOB_SUFFIX);
    let copy = output_directory.join(format!("{job}.tex"));
    if std::fs::write(&copy, document).is_err() {
        return Some(None);
    }
    for extension in FRAME_STATE {
        let (from, to) = (output_directory.join(format!("{stem}.{extension}")), output_directory.join(format!("{job}.{extension}")));
        if std::fs::copy(&from, &to).is_err() {
            std::fs::remove_file(&to).ok();
        }
    }
    // The copy has the main file's preamble, so the deck's format fits it. Only
    // one that has made a good PDF is used, and none is built for a frame.
    let format = (request.engine == Engine::PdfLatex)
        .then(|| Preamble::of(&copy, output_directory))
        .flatten()
        .filter(|format| format.state() == State::Trusted)
        .map(|format| format.name());
    let mut invocation = latex_invocation(request.engine, &format!("{OUTPUT_DIRECTORY}/{job}.tex"), format.as_deref(), false, false);
    invocation.args.insert(0, format!("-jobname={job}"));
    let run = run_process(&invocation, cwd, &request.tex_folders, events, cancelled, group).await?;
    let pdf = output_directory.join(format!("{job}.pdf"));
    // Something the frame needs from the rest of the body, or a real error: the
    // whole deck tells which, with the errors where they belong.
    if !run.success || !written_since(&pdf, started_at) {
        return Some(None);
    }
    let log = std::fs::read(output_directory.join(format!("{job}.log"))).unwrap_or_default();
    let mut diagnostics = parse::parse_latex_log(&String::from_utf8_lossy(&log), cwd);
    // One run is all a frame gets, and the deck's build takes care of the reruns.
    diagnostics.retain(|diagnostic| !(diagnostic.severity == Severity::Warning && diagnostic.message.contains("Rerun")));
    for diagnostic in &mut diagnostics {
        if diagnostic.file.as_deref() == Some(copy.as_path()) {
            diagnostic.file = Some(request.main.clone());
        }
    }
    frame::mark_overflows(&mut diagnostics, &request.main);
    explain::locate(&mut diagnostics, &request.main);
    let synctex = output_directory.join(format!("{job}.synctex.gz"));
    Some(Some(BuildOutcome {
        success: true,
        pdf: Some(pdf),
        synctex: synctex.is_file().then_some(synctex),
        diagnostics,
        duration: started.elapsed(),
        last_good_pdf: None,
        frame: Some(FramePreview { lines, copy }),
    }))
}

fn written_since(path: &Path, since: SystemTime) -> bool {
    std::fs::metadata(path).and_then(|metadata| metadata.modified()).is_ok_and(|modified| modified >= since)
}

/// What BibTeX or biber found in the bibliography and worked around, each
/// problem at its entry, when the last run wrote a log.
fn bibliography_problems(cwd: &Path, output_directory: &Path, stem: &str, since: SystemTime) -> Vec<Diagnostic> {
    let path = output_directory.join(format!("{stem}.blg"));
    if !written_since(&path, since) {
        return Vec::new();
    }
    let blg = std::fs::read(&path).map(|blg| String::from_utf8_lossy(&blg).into_owned()).unwrap_or_default();
    blg::parse(&blg, cwd)
}

/// Whether the last LaTeX run left work that only latexmk does: BibTeX or
/// Biber for the bibliography, or makeindex for an index, a glossary or a
/// nomenclature.
fn needs_latexmk(cwd: &Path, output_directory: &Path, stem: &str) -> bool {
    let read = |extension: &str| std::fs::read(output_directory.join(format!("{stem}.{extension}"))).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    let log = read("log").unwrap_or_default();
    let asks = ["Please (re)run Biber", "Please (re)run BibTeX", "Please rerun BibTeX", "Please rerun Biber"];
    if asks.iter().any(|ask| log.contains(ask)) || log.contains(&format!("No file {stem}.bbl")) {
        return true;
    }
    // A new \addbibresource or \nocite changes only the .bcf, which biber
    // reads: its sources and keys differ from those of the last biber run.
    if let Some(citations) = bcf_citations(output_directory, stem) {
        if read("bcf-keys").ok().as_deref() != Some(citations.as_str()) {
            return true;
        }
    }
    if ["idx", "glo", "nlo"].iter().any(|extension| output_directory.join(format!("{stem}.{extension}")).is_file()) {
        return true;
    }
    let modified = |path: &Path| std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok();
    let Some(bbl_time) = modified(&output_directory.join(format!("{stem}.bbl"))) else {
        return false;
    };
    // An edited .bib file changes the bibliography without LaTeX noticing,
    // also one in a folder of its own, as the last run named them.
    let mut bibs = blg::bibliographies(cwd, output_directory, stem);
    if bibs.is_empty() {
        bibs = std::fs::read_dir(cwd).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|extension| extension == "bib")).collect();
    }
    if bibs.iter().any(|bib| modified(bib).is_some_and(|bib| bib > bbl_time)) {
        return true;
    }
    // A new \cite that the bibliography does not have yet shows up as
    // undefined. A key the last run could not find anywhere needs no new
    // run until a bibliography changes, which the check above catches.
    let bbl = read("bbl").unwrap_or_default();
    let not_found = read("blg").map(|blg| blg::not_found(&blg)).unwrap_or_default();
    blg::undefined_citations(&log).iter().any(|key| !not_found.contains(key) && !bbl.contains(&format!("{{{key}}}")))
}

/// The lines of the `.bcf` that decide what biber writes: the data sources
/// and the cited keys. None without a `.bcf`, as with BibTeX.
fn bcf_citations(output_directory: &Path, stem: &str) -> Option<String> {
    let bcf = std::fs::read_to_string(output_directory.join(format!("{stem}.bcf"))).ok()?;
    let lines: Vec<&str> = bcf.lines().map(str::trim).filter(|line| line.starts_with("<bcf:datasource") || line.starts_with("<bcf:citekey")).collect();
    Some(lines.join("\n"))
}

/// Keeps what the `.bcf` asked for when latexmk last ran biber.
fn remember_citations(output_directory: &Path, stem: &str) {
    if let Some(citations) = bcf_citations(output_directory, stem) {
        let _ = std::fs::write(output_directory.join(format!("{stem}.bcf-keys")), citations);
    }
}

/// Picks the most useful line. latexmk prints a summary after its other output.
fn failure_summary(stderr: &str) -> &str {
    let mut lines = stderr.lines();
    let summary = stderr
        .lines()
        .position(|line| line.starts_with("Collected error summary"))
        .and_then(|position| stderr.lines().nth(position + 1));
    summary
        .map(str::trim)
        .or_else(|| lines.find(|line| !line.trim().is_empty()))
        .unwrap_or("The build failed. See the log.")
}

fn failure(message: String, started: Instant) -> BuildOutcome {
    BuildOutcome {
        success: false,
        pdf: None,
        synctex: None,
        last_good_pdf: None,
        frame: None,
        diagnostics: vec![Diagnostic {
            file: None,
            line: None,
            column: None,
            severity: Severity::Error,
            message,
            ..Default::default()
        }],
        duration: started.elapsed(),
    }
}

/// `latexmk` lets latexmk run LaTeX, when it is there, instead of LaTeX itself.
fn invocation(request: &BuildRequest, input: &str, stem: &str, format: Option<&str>, latexmk: bool, font_map: bool) -> Invocation {
    let strings = |args: &[&str]| args.iter().map(ToString::to_string).collect::<Vec<_>>();
    let pdf = format!("{OUTPUT_DIRECTORY}/{stem}.pdf");
    let engine = request.engine;
    match engine {
        Engine::Slidev => slidev_invocation(request, input, &pdf),
        Engine::Typst => Invocation {
            program: None,
            tool: "typst",
            args: match request.variant {
                Variant::Full => strings(&["compile", "--root", ".", input, &pdf]),
                Variant::Handout => strings(&["compile", "--root", ".", "--input", "handout=true", input, &pdf]),
                Variant::Script => strings(&["compile", "--root", ".", "--input", "mode=script", input, &pdf]),
            },
            env: Vec::new(),
        },
        Engine::Tectonic => Invocation {
            program: None,
            tool: "tectonic",
            args: strings(&["--untrusted", "--synctex", "--keep-logs", "--outdir", OUTPUT_DIRECTORY, input]),
            env: Vec::new(),
        },
        Engine::Pandoc => Invocation {
            program: None,
            tool: "pandoc",
            args: strings(&[input, "-o", &pdf, "--pdf-engine=typst"]),
            env: Vec::new(),
        },
        Engine::PdfLatex | Engine::LuaLatex => latex_invocation(engine, input, format, latexmk, font_map),
    }
}

/// Slidev's export, one page per click, with a bookmark for each titled
/// slide; a handout keeps one page per slide.
fn slidev_invocation(request: &BuildRequest, input: &str, pdf: &str) -> Invocation {
    let (program, mut args) = slidev::command(&request.main).map_or((None, Vec::new()), |(program, args)| (Some(program), args));
    args.extend(["export", input, "--output", pdf, "--with-toc", "--timeout", "60000"].map(String::from));
    if request.variant != Variant::Handout {
        args.push("--with-clicks".into());
    }
    if let Some(browser) = slidev::browser() {
        args.push("--executable-path".into());
        args.push(browser.to_string_lossy().into_owned());
    }
    Invocation { tool: "slidev", program, args, env: vec![("NO_COLOR", "1".to_string()), ("FORCE_COLOR", "0".to_string())] }
}

/// Builds the format if the preamble has earned one. `None` inside means a normal run,
/// and only a cancelled build ends up as `None` outside.
async fn prepare_format(
    request: &BuildRequest,
    cwd: &Path,
    output_directory: &Path,
    input: &str,
    events: &mpsc::Sender<BuildEvent>,
    cancelled: &mut oneshot::Receiver<()>,
    group: &Running,
) -> Option<Option<Preamble>> {
    let (Some(preamble), Some(compiler)) = (Preamble::of(&request.main, output_directory), find_tool("pdflatex")) else {
        return Some(None);
    };
    let state = preamble.state();
    // Only this preamble's format is of use. A new preamble may still be undone,
    // so the old format stays until the new one settles.
    if state != State::New {
        preamble.remove_others();
    }
    match state {
        State::New => {
            preamble.mark_seen();
            Some(None)
        }
        State::Unsuitable => Some(None),
        State::Untested | State::Trusted => Some(Some(preamble)),
        State::Wanted => {
            let name = preamble.name();
            let args = [
                "-ini",
                "-interaction=nonstopmode",
                "-no-shell-escape",
                "-recorder",
                &format!("-output-directory={OUTPUT_DIRECTORY}"),
                &format!("-jobname={name}"),
                "&pdflatex",
                // Kept in the format, so every build with it compresses less.
                PDF_COMPRESSION,
                input,
            ];
            let build = Invocation {
                program: None,
                tool: "pdflatex",
                args: args.iter().map(ToString::to_string).collect(),
                env: Vec::new(),
            };
            let started = SystemTime::now();
            let run = run_process(&build, cwd, &request.tex_folders, events, cancelled, group).await?;
            if run.success && preamble.finish_format(cwd, &request.main, &compiler, started) {
                Some(Some(preamble))
            } else {
                preamble.mark_unsuitable();
                Some(None)
            }
        }
    }
}

/// Makes TeX, BibTeX and Biber look in `folders` after the project and before
/// the installation. The leading `.` keeps the project first, the trailing
/// separator the installation's own paths.
fn search_env(folders: &[PathBuf]) -> Vec<(&'static str, String)> {
    if folders.is_empty() {
        return Vec::new();
    }
    let mut path = String::from(".");
    for folder in folders {
        path.push(SEARCH_SEPARATOR);
        path.push_str(&folder.to_string_lossy());
    }
    path.push(SEARCH_SEPARATOR);
    ["TEXINPUTS", "BIBINPUTS", "BSTINPUTS"].into_iter().map(|name| (name, path.clone())).collect()
}

/// What separates folders in TeX's search paths: kpathsea takes `;` on Windows.
const SEARCH_SEPARATOR: char = if cfg!(windows) { ';' } else { ':' };

fn latex_invocation(engine: Engine, input: &str, format: Option<&str>, latexmk: bool, font_map: bool) -> Invocation {
    // A long line limit keeps file names and messages in the log on one line.
    // The limit is set per program, because BibTeX aborts on a value this high.
    let mut env = vec![("max_print_line_pdflatex", "100000".to_string()), ("max_print_line_lualatex", "100000".to_string())];
    if format.is_some() {
        // The trailing separator keeps the normal search path.
        env.push(("TEXFORMATS", format!("{OUTPUT_DIRECTORY}{SEARCH_SEPARATOR}")));
    }
    let font_map = font_map && engine == Engine::PdfLatex;
    if font_map {
        env.push(("TEXFONTMAPS", format!("{OUTPUT_DIRECTORY}{SEARCH_SEPARATOR}")));
    }
    let common = ["-interaction=nonstopmode", "-file-line-error", "-synctex=1", "-no-shell-escape"];
    if latexmk && find_tool("latexmk").is_some() {
        // -norc ignores latexmkrc files, which can run arbitrary commands from a project.
        let mode = if engine == Engine::LuaLatex { "-lualatex" } else { "-pdf" };
        // -f carries on past BibTeX's complaints, such as a missing field in
        // one entry, which otherwise stop latexmk before LaTeX reads the
        // bibliography. LaTeX's own log still decides whether the build worked.
        let mut args = vec!["-norc".to_string(), "-f".to_string(), mode.to_string(), "-e".to_string(), LATEXMK_RULES.to_string()];
        args.extend(common.iter().map(ToString::to_string));
        if let Some(format) = format {
            args.push(format!("-pdflatex=pdflatex %O \"&{format}\" %S"));
        }
        args.push(format!("-outdir={OUTPUT_DIRECTORY}"));
        args.push(input.to_string());
        return Invocation { program: None, tool: "latexmk", args, env };
    }
    let mut args: Vec<String> = common.iter().map(ToString::to_string).collect();
    // The list of files read, for the fonts of the project's own font map.
    args.push("-recorder".to_string());
    if font_map {
        // A font the map lacks ends the run, which then repeats with a
        // larger map, instead of becoming a slow and blurry bitmap.
        args.push("-no-mktex=pk".to_string());
    }
    args.push(format!("-output-directory={OUTPUT_DIRECTORY}"));
    if let Some(format) = format {
        args.push(format!("&{format}"));
    }
    args.push(input.to_string());
    Invocation {
        program: None,
        tool: if engine == Engine::LuaLatex { "lualatex" } else { "pdflatex" },
        args,
        env,
    }
}

/// Walks the output directory, because `\\include` mirrors the source folders there.
fn remove_latex_state(directory: &Path) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            remove_latex_state(&path);
        } else {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if LATEX_STATE_EXTENSIONS.iter().any(|extension| name.ends_with(&format!(".{extension}"))) {
                std::fs::remove_file(path).ok();
            }
        }
    }
}

fn mirror_directories(source: &Path, target: &Path) {
    let Ok(entries) = std::fs::read_dir(source) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let child = target.join(&name);
            if std::fs::create_dir_all(&child).is_ok() {
                mirror_directories(&entry.path(), &child);
            }
        }
    }
}

/// Runs the tool in its own process group, so that cancelling also ends the
/// programs it started. Returns `None` when cancelled.
async fn run_process(
    invocation: &Invocation,
    cwd: &Path,
    folders: &[PathBuf],
    events: &mpsc::Sender<BuildEvent>,
    cancelled: &mut oneshot::Receiver<()>,
    running_group: &Running,
) -> Option<RunResult> {
    let program = invocation.program.clone().or_else(|| find_tool(invocation.tool))?;
    let mut command = Command::new(program);
    if invocation.tool == "tectonic" {
        for folder in folders {
            command.arg("-Z").arg(format!("search-path={}", folder.display()));
        }
    }
    command
        .args(&invocation.args)
        .current_dir(cwd)
        .envs(child_env())
        .envs(search_env(folders))
        .envs(invocation.env.iter().map(|(name, value)| (*name, value.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let (mut child, group) = match process::spawn_async(&mut command) {
        Ok(started) => started,
        Err(error) => {
            return Some(RunResult {
                success: false,
                stderr: format!("Cannot start {}: {error}", invocation.tool),
            });
        }
    };
    let group = group.map(Arc::new);
    let store = |group: Option<Arc<Group>>| *running_group.lock().expect("the group lock is not poisoned") = group;
    store(group.clone());
    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");
    let out_task = tokio::spawn(forward_lines(stdout, events.clone()));
    let err_task = tokio::spawn(forward_lines(stderr, events.clone()));

    let (out_abort, err_abort) = (out_task.abort_handle(), err_task.abort_handle());
    let status = tokio::select! {
        status = child.wait() => status,
        _ = &mut *cancelled => {
            stop_group(group.as_deref(), &mut child).await;
            out_abort.abort();
            err_abort.abort();
            store(None);
            return None;
        }
        _ = tokio::time::sleep(RUN_TIME_LIMIT) => {
            stop_group(group.as_deref(), &mut child).await;
            out_abort.abort();
            err_abort.abort();
            store(None);
            return Some(RunResult {
                success: false,
                stderr: format!("{} ran for {} minutes and was stopped.", invocation.tool, RUN_TIME_LIMIT.as_secs() / 60),
            });
        }
    };
    // A program left behind can hold the pipes open for as long as it likes, and
    // waiting for it would block every later build.
    let drained = async {
        out_task.await.ok();
        err_task.await.unwrap_or_default()
    };
    let stderr = match tokio::time::timeout(DRAIN_GRACE, drained).await {
        Ok(stderr) => stderr,
        Err(_) => {
            if let Some(group) = &group {
                group.kill();
            }
            out_abort.abort();
            err_abort.abort();
            String::new()
        }
    };
    store(None);
    Some(RunResult {
        success: status.is_ok_and(|status| status.success()),
        stderr,
    })
}

async fn stop_group(group: Option<&Group>, child: &mut tokio::process::Child) {
    if let Some(group) = group {
        group.terminate();
    }
    if tokio::time::timeout(KILL_GRACE, child.wait()).await.is_err() {
        if let Some(group) = group {
            group.kill();
        }
        child.kill().await.ok();
    }
}

async fn forward_lines(
    stream: impl AsyncRead + Unpin,
    events: mpsc::Sender<BuildEvent>,
) -> String {
    let mut reader = BufReader::new(stream);
    let mut collected = String::new();
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        match (&mut reader).take(MAX_LINE_BYTES).read_until(b'\n', &mut bytes).await {
            Ok(0) | Err(_) => return collected,
            Ok(_) => {
                // TeX can print bytes that are not UTF-8.
                let line = String::from_utf8_lossy(&bytes);
                collected.push_str(&line);
                keep_tail(&mut collected);
                events.send(BuildEvent::Output(line.into_owned())).await.ok();
            }
        }
    }
}

/// Keeps the end of the output. Cutting only at twice the size keeps this cheap.
fn keep_tail(text: &mut String) {
    if text.len() > OUTPUT_TAIL_BYTES * 2 {
        let cut = text.ceil_char_boundary(text.len() - OUTPUT_TAIL_BYTES);
        text.drain(..cut);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn finish(mut receiver: mpsc::Receiver<BuildEvent>) -> BuildEvent {
        let mut last = None;
        while let Some(event) = receiver.recv().await {
            last = Some(event);
        }
        last.expect("a build sends events")
    }

    fn block_on<T>(future: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(future)
    }

    #[test]
    #[cfg(unix)]
    fn a_program_left_behind_does_not_block_the_build() {
        let invocation = Invocation {
            program: None,
            tool: "sh",
            args: vec!["-c".to_string(), "sleep 60 & echo done; exit 0".to_string()],
            env: Vec::new(),
        };
        let (events, mut receiver) = mpsc::channel(EVENT_CAPACITY);
        let (_cancel, mut cancelled) = oneshot::channel();
        let group = StdMutex::new(None);
        let directory = tempfile::tempdir().unwrap();
        let started = std::time::Instant::now();
        let result = block_on(run_process(&invocation, directory.path(), &[], &events, &mut cancelled, &group)).unwrap();
        assert!(result.success);
        assert!(started.elapsed() < Duration::from_secs(20));
        assert!(group.lock().unwrap().is_none());
        receiver.close();
    }

    #[test]
    fn output_keeps_only_its_end() {
        let mut text = "ä".repeat(OUTPUT_TAIL_BYTES * 2);
        text.push('z');
        keep_tail(&mut text);
        assert!(text.len() <= OUTPUT_TAIL_BYTES + 1);
        assert!(text.ends_with('z'));
    }

    #[test]
    fn typst_build_produces_pdf_then_reports_errors() {
        if find_tool("typst").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let main = root.join("main.typ");
        std::fs::write(&main, "= Hello\n").unwrap();
        let manager = BuildManager::new();
        let request = BuildRequest { root: root.clone(), main: main.clone(), engine: Engine::Typst, clean: false, frame: None, tex_folders: Vec::new(), variant: Variant::Full };

        let BuildEvent::Finished(outcome) = block_on(finish(manager.start(request.clone()))) else {
            panic!("the build did not finish");
        };
        assert!(outcome.success, "{:?}", outcome.diagnostics);
        assert!(outcome.pdf.is_some());

        std::fs::write(&main, "= Hello\n#foo(\n").unwrap();
        let BuildEvent::Finished(outcome) = block_on(finish(manager.start(request))) else {
            panic!("the build did not finish");
        };
        assert!(!outcome.success);
        assert_eq!(outcome.diagnostics[0].file.as_deref(), Some(main.as_path()));
    }

    #[test]
    fn bibliography_problems_come_one_by_one_from_a_fresh_log() {
        let directory = tempfile::tempdir().unwrap();
        let before = SystemTime::now() - std::time::Duration::from_secs(5);
        assert!(bibliography_problems(directory.path(), directory.path(), "main", before).is_empty());
        std::fs::write(directory.path().join("references.bib"), "@article{a2020, title = {T}}\n").unwrap();
        let blg = "Database file #1: references.bib\n`journal' is a missing field, not a string, for entry a2020\nwhile executing---line 1733 of file style.bst\n(There were 44 error messages)\n";
        std::fs::write(directory.path().join("main.blg"), blg).unwrap();
        let problems = bibliography_problems(directory.path(), directory.path(), "main", before);
        assert_eq!(problems.len(), 1);
        assert_eq!((problems[0].severity, problems[0].line), (Severity::Warning, Some(1)));
        assert!(problems[0].message.contains("for entry a2020"), "{}", problems[0].message);
        // A log from before this build says nothing about it.
        assert!(bibliography_problems(directory.path(), directory.path(), "main", SystemTime::now() + std::time::Duration::from_secs(60)).is_empty());
    }

    #[test]
    fn a_new_citation_or_an_edited_bib_in_a_folder_needs_latexmk() {
        let directory = tempfile::tempdir().unwrap();
        let (cwd, build) = (directory.path(), directory.path().join(".build"));
        std::fs::create_dir_all(&build).unwrap();
        std::fs::create_dir(cwd.join("refs")).unwrap();
        std::fs::write(cwd.join("refs/main.bib"), "@misc{old}").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(build.join("main.aux"), "\\bibdata{refs/main}\n").unwrap();
        std::fs::write(build.join("main.bbl"), "\\bibitem{old}\n").unwrap();
        std::fs::write(build.join("main.blg"), "Warning--I didn't find a database entry for \"typo\"\n").unwrap();
        std::fs::write(build.join("main.log"), "LaTeX Warning: Citation `typo' on page 1 undefined on input line 3.\n").unwrap();
        // A key no bibliography had last time needs no new run.
        assert!(!needs_latexmk(cwd, &build, "main"));
        std::fs::write(build.join("main.log"), "LaTeX Warning: Citation `new' on page 1 undefined on input line 3.\n").unwrap();
        assert!(needs_latexmk(cwd, &build, "main"));
        std::fs::write(build.join("main.log"), "").unwrap();
        assert!(!needs_latexmk(cwd, &build, "main"));
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(cwd.join("refs/main.bib"), "@misc{old}\n@misc{new}").unwrap();
        assert!(needs_latexmk(cwd, &build, "main"));
    }

    #[test]
    fn a_new_bibliography_or_nocite_in_the_bcf_needs_biber() {
        let directory = tempfile::tempdir().unwrap();
        let (cwd, build) = (directory.path(), directory.path().join(".build"));
        std::fs::create_dir_all(&build).unwrap();
        std::fs::write(cwd.join("refs.bib"), "@misc{old}").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let bcf = |extra: &str| format!("<bcf:controlfile>\n  <bcf:datasource type=\"file\" datatype=\"bibtex\" glob=\"false\">refs.bib</bcf:datasource>\n{extra}  <bcf:citekey order=\"1\" intorder=\"1\">old</bcf:citekey>\n</bcf:controlfile>\n");
        std::fs::write(build.join("main.bcf"), bcf("")).unwrap();
        std::fs::write(build.join("main.bbl"), "\\entry{old}\n").unwrap();
        std::fs::write(build.join("main.log"), "").unwrap();
        // No record of the last biber run: one run of latexmk makes it.
        assert!(needs_latexmk(cwd, &build, "main"));
        remember_citations(&build, "main");
        assert!(!needs_latexmk(cwd, &build, "main"));
        std::fs::write(build.join("main.bcf"), bcf("  <bcf:datasource type=\"file\" datatype=\"bibtex\" glob=\"false\">more.bib</bcf:datasource>\n")).unwrap();
        assert!(needs_latexmk(cwd, &build, "main"));
        remember_citations(&build, "main");
        assert!(!needs_latexmk(cwd, &build, "main"));
        std::fs::write(build.join("main.bcf"), bcf("  <bcf:citekey order=\"2\" intorder=\"1\" nocite=\"1\">*</bcf:citekey>\n")).unwrap();
        assert!(needs_latexmk(cwd, &build, "main"));
    }

    #[test]
    fn failure_summary_prefers_latexmk_summary() {
        let stderr = "Rc files read:\nCollected error summary (may duplicate other messages):\n  bibtex main: failed\n";
        assert_eq!(failure_summary(stderr), "bibtex main: failed");
        assert_eq!(failure_summary("\nboom\n"), "boom");
        assert_eq!(failure_summary(""), "The build failed. See the log.");
    }

    #[test]
    fn missing_tool_is_a_diagnostic() {
        let outcome = failure("typst is not installed.".into(), Instant::now());
        assert_eq!(outcome.diagnostics[0].severity, Severity::Error);
        assert!(outcome.pdf.is_none());
    }

    fn build_file(name: &str, source: &str, engine: Engine, clean: bool, prepare: impl Fn(&Path)) -> BuildOutcome {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let main = root.join(name);
        std::fs::write(&main, source).unwrap();
        prepare(&root);
        let request = BuildRequest { root, main, engine, clean, frame: None, tex_folders: Vec::new(), variant: Variant::Full };
        let BuildEvent::Finished(outcome) = block_on(finish(BuildManager::new().start(request))) else {
            panic!("the build did not finish");
        };
        outcome
    }

    /// Runs real compilers, so that the explanations follow what they print.
    #[test]
    fn real_latex_errors_are_explained_and_located() {
        if find_tool("pdflatex").is_none() {
            return;
        }
        let head = "\\documentclass{article}\n\\begin{document}\n";
        let cases: &[(&str, &str, usize, Option<usize>)] = &[
            ("Hello \\fracc{1}{2}\n\\end{document}\n", "\\fracc", 3, Some(7)),
            ("$\\mathbb{R}$\n\\end{document}\n", "\\mathbb", 3, Some(2)),
            ("a_b\n\\end{document}\n", "math mode", 3, Some(2)),
            ("oops}\n\\end{document}\n", "closing }", 3, Some(5)),
            ("a & b\n\\end{document}\n", "&", 3, Some(3)),
            ("\\textbf{oops\n\\end{document}\n", "\\textbf", 3, None),
            ("\\begin{itemize}\n\\item a\n\\end{enumerate}\n\\end{document}\n", "\\begin{itemize}", 5, Some(15)),
            ("\\begin{foo}\na\n\\end{foo}\n\\end{document}\n", "environment foo", 3, Some(11)),
            ("hello\n", "\\end{document}", 3, None),
        ];
        for (body, title, line, column) in cases {
            let outcome = build_file("main.tex", &format!("{head}{body}"), Engine::PdfLatex, false, |_| {});
            assert!(!outcome.success, "{body}");
            let first = &outcome.diagnostics[0];
            let explanation = explain::explain(first).unwrap_or_else(|| panic!("no explanation: {first:?}"));
            assert!(explanation.title.contains(title), "{body}: {explanation:?}");
            assert_eq!(first.line, Some(*line), "{body}: {first:?}");
            assert_eq!(first.column, *column, "{body}: {first:?}");
            assert!(first.file.as_deref().is_some_and(|file| file.ends_with("main.tex")), "{first:?}");
        }
    }

    #[test]
    fn real_missing_package_points_at_usepackage() {
        if find_tool("pdflatex").is_none() {
            return;
        }
        let source = "\\documentclass{article}\n\\usepackage{nosuchpkg}\n\\begin{document}\nx\n\\end{document}\n";
        let outcome = build_file("main.tex", source, Engine::PdfLatex, false, |_| {});
        assert_eq!(outcome.diagnostics.iter().filter(|diagnostic| diagnostic.severity == Severity::Error).count(), 1);
        let first = &outcome.diagnostics[0];
        assert_eq!(first.line, Some(2), "{first:?}");
        assert!(explain::explain(first).unwrap().title.contains("package nosuchpkg"));
    }

    #[test]
    fn real_typst_errors_are_explained_and_located() {
        if find_tool("typst").is_none() {
            return;
        }
        let outcome = build_file("My Note.typ", "= Hi\n$foo$\n", Engine::Typst, false, |_| {});
        let first = &outcome.diagnostics[0];
        assert!(first.file.as_deref().is_some_and(|file| file.ends_with("My Note.typ")), "{first:?}");
        assert_eq!((first.line, first.column, first.length), (Some(2), Some(2), Some(3)));
        assert!(first.hint.is_some());
        assert!(explain::explain(first).unwrap().title.contains("foo"));
    }

    #[test]
    fn names_with_spaces_compile() {
        if find_tool("typst").is_some() {
            let outcome = build_file("My Note.typ", "= Hi\n", Engine::Typst, false, |_| {});
            assert!(outcome.success && outcome.pdf.is_some(), "{:?}", outcome.diagnostics);
        }
        if find_tool("pdflatex").is_some() {
            let source = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
            let outcome = build_file("my file.tex", source, Engine::PdfLatex, false, |_| {});
            assert!(outcome.success && outcome.pdf.is_some(), "{:?}", outcome.diagnostics);
        }
    }

    /// A broken .aux from an earlier run would stop a correct document for good.
    #[test]
    fn broken_latex_state_recovers_without_help() {
        if find_tool("pdflatex").is_none() {
            return;
        }
        let source = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
        let corrupt = |root: &Path| {
            std::fs::create_dir_all(root.join(".build")).unwrap();
            std::fs::write(root.join(".build/main.aux"), "\\relax\n\\brokencommand{\n").unwrap();
        };
        let outcome = build_file("main.tex", source, Engine::PdfLatex, false, corrupt);
        assert!(outcome.success, "{:?}", outcome.diagnostics);
    }

    fn latex_project_builds(root: &Path, main: &Path, times: usize) -> Vec<BuildOutcome> {
        let manager = BuildManager::new();
        let request = BuildRequest { root: root.to_path_buf(), main: main.to_path_buf(), engine: Engine::PdfLatex, clean: false, frame: None, tex_folders: Vec::new(), variant: Variant::Full };
        (0..times)
            .map(|_| match block_on(finish(manager.start(request.clone()))) {
                BuildEvent::Finished(outcome) => outcome,
                _ => panic!("the build did not finish"),
            })
            .collect()
    }

    fn format_files(root: &Path) -> usize {
        std::fs::read_dir(root.join(".build"))
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".fmt"))
            .count()
    }

    #[test]
    fn a_repeated_preamble_gets_a_format_and_errors_stay_real() {
        if find_tool("pdflatex").is_none() || find_tool("kpsewhich").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let main = root.join("main.tex");
        std::fs::write(&main, "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n").unwrap();

        let outcomes = latex_project_builds(&root, &main, 3);
        assert!(outcomes.iter().all(|outcome| outcome.success && outcome.pdf.is_some()));
        assert_eq!(format_files(&root), 1);

        // A typo in the text is reported as such and does not cost the format.
        std::fs::write(&main, "\\documentclass{article}\n\\begin{document}\n\\undefinedthing\n\\end{document}\n").unwrap();
        let outcome = latex_project_builds(&root, &main, 1).remove(0);
        assert!(!outcome.success);
        assert!(outcome.diagnostics.iter().any(|diagnostic| diagnostic.line == Some(3)), "{:?}", outcome.diagnostics);
        assert_eq!(format_files(&root), 1);
    }

    #[test]
    fn an_index_keeps_its_entries_with_a_format() {
        if find_tool("pdflatex").is_none() || find_tool("kpsewhich").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let main = root.join("main.tex");
        std::fs::write(&main, "\\documentclass{article}\n\\makeindex\n\\begin{document}\nx\\index{x}\n\\end{document}\n").unwrap();
        let outcomes = latex_project_builds(&root, &main, 3);
        assert!(outcomes.iter().all(|outcome| outcome.success));
        assert!(std::fs::read_to_string(root.join(".build/main.idx")).unwrap().contains("indexentry{x}"));
    }

    #[test]
    fn a_package_that_opens_a_file_keeps_it_with_a_format() {
        if find_tool("pdflatex").is_none() || find_tool("kpsewhich").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let main = root.join("main.tex");
        std::fs::write(root.join("local.sty"), "\\newwrite\\extra\n\\immediate\\openout\\extra=extra.txt\n").unwrap();
        std::fs::write(&main, "\\documentclass{article}\n\\usepackage{local}\n\\begin{document}\nx\\immediate\\write\\extra{hello}\n\\end{document}\n").unwrap();
        let outcomes = latex_project_builds(&root, &main, 3);
        assert!(outcomes.iter().all(|outcome| outcome.success));
        assert_eq!(format_files(&root), 1);
        assert!(std::fs::read_to_string(root.join(".build/extra.txt")).unwrap().contains("hello"));
    }

    #[test]
    fn failed_build_keeps_the_last_good_pdf() {
        if find_tool("typst").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let main = root.join("main.typ");
        std::fs::write(&main, "#foo(\n").unwrap();
        std::fs::create_dir_all(root.join(".build")).unwrap();
        std::fs::write(root.join(".build/main.pdf"), "old").unwrap();
        let request = BuildRequest { root, main, engine: Engine::Typst, clean: false, frame: None, tex_folders: Vec::new(), variant: Variant::Full };
        let BuildEvent::Finished(outcome) = block_on(finish(BuildManager::new().start(request))) else {
            panic!("the build did not finish");
        };
        assert!(outcome.pdf.is_none());
        let last_good = outcome.last_good_pdf.expect("the old PDF stays");
        assert_eq!(std::fs::read(last_good).unwrap(), b"old");
    }
}

#[cfg(test)]
mod speed {
    use super::*;

    const DOCUMENT: &str = "\\documentclass{article}\n\\usepackage{amsmath}\n\\usepackage{hyperref}\n\\title{Welcome}\n\\author{You}\n\\begin{document}\n\\maketitle\n\\section{How}\\label{s}\nText, see \\ref{s}. EDIT\n\\begin{equation} e^{i\\pi} + 1 = 0 \\end{equation}\n\\end{document}\n";

    /// Times a run of builds as when typing, for a look by hand:
    /// cargo test -p build speed -- --ignored --nocapture
    #[test]
    #[ignore]
    fn typing_with_pdflatex() {
        let directory = tempfile::tempdir().unwrap();
        let main = directory.path().join("main.tex");
        let manager = BuildManager::new();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        for edit in 0..8 {
            std::fs::write(&main, DOCUMENT.replace("EDIT", &format!("edit {edit}"))).unwrap();
            let request = BuildRequest { root: directory.path().to_path_buf(), main: main.clone(), engine: Engine::PdfLatex, clean: false, frame: None, tex_folders: Vec::new(), variant: Variant::Full };
            let mut events = manager.start(request);
            let outcome = runtime.block_on(async {
                let mut outcome = None;
                while let Some(event) = events.recv().await {
                    if let BuildEvent::Finished(finished) = event {
                        outcome = Some(finished);
                    }
                }
                outcome.unwrap()
            });
            assert!(outcome.success, "{:?}", outcome.diagnostics);
            println!("edit {edit}: {:?}", outcome.duration);
        }
    }
}

#[cfg(test)]
mod direct_latex {
    use super::*;

    fn compile(manager: &BuildManager, main: &Path) -> BuildOutcome {
        compile_frame(manager, main, None)
    }

    fn request_for(main: &Path, frame: Option<usize>) -> BuildRequest {
        BuildRequest { root: main.parent().unwrap().to_path_buf(), main: main.to_path_buf(), engine: Engine::PdfLatex, clean: false, frame, tex_folders: Vec::new(), variant: Variant::Full }
    }

    fn compile_frame(manager: &BuildManager, main: &Path, frame: Option<usize>) -> BuildOutcome {
        finish(manager.start(request_for(main, frame)))
    }

    fn finish(mut events: mpsc::Receiver<BuildEvent>) -> BuildOutcome {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let mut outcome = None;
            while let Some(event) = events.recv().await {
                if let BuildEvent::Finished(finished) = event {
                    outcome = Some(finished);
                }
            }
            outcome.unwrap()
        })
    }

    fn pdf_text(pdf: &Path) -> String {
        let output = std::process::Command::new("pdftotext").arg(pdf).arg("-").output().unwrap();
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn bitmap_fonts(pdf: &Path) -> bool {
        let output = std::process::Command::new("pdffonts").arg(pdf).output().unwrap();
        String::from_utf8_lossy(&output.stdout).contains("Type 3")
    }

    /// Needs MacTeX and poppler: cargo test -p build script -- --ignored
    #[test]
    #[ignore]
    fn a_script_holds_the_prose_and_the_frames_without_overlays() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::create_dir(directory.path().join("lectures")).unwrap();
        let main = directory.path().join("course.tex");
        let source = "\\documentclass[ignorenonframetext,\n  aspectratio=169]{beamer}\n\\usetheme{Madrid}\n\\title{Course}\n\\begin{document}\n\\input{lectures/01}\n\\end{document}\n";
        std::fs::write(&main, source).unwrap();
        std::fs::write(
            directory.path().join("lectures/01.tex"),
            "\\section{Sets}\nProse for the script only.\n\\begin{frame}{Sets}\n\\only<1>{First}\\only<2>{Second}\n\\end{frame}\n\\mode<article>{Article words.}\n",
        )
        .unwrap();
        let manager = BuildManager::new();
        let deck = compile(&manager, &main);
        assert!(deck.success, "{:?}", deck.diagnostics);
        assert!(!pdf_text(deck.pdf.as_ref().unwrap()).contains("Prose for the script"));
        let script = finish(manager.start(BuildRequest { variant: Variant::Script, ..request_for(&main, None) }));
        assert!(script.success, "{:?}", script.diagnostics);
        let pdf = script.pdf.unwrap();
        assert_eq!(pdf.file_name().unwrap(), "course-script.pdf");
        let text = pdf_text(&pdf);
        assert!(["Prose for the script only", "Article words", "Sets"].iter().all(|words| text.contains(words)), "{text}");
        assert_eq!(std::fs::read_to_string(&main).unwrap(), source);
    }

    /// Needs MacTeX and poppler: cargo test -p build direct_latex -- --ignored
    #[test]
    #[ignore]
    fn a_handout_has_one_page_per_frame_and_leaves_the_source_alone() {
        let directory = tempfile::tempdir().unwrap();
        let main = directory.path().join("talk.tex");
        let source = "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}{Steps}\n\\only<1>{First}\\only<2>{Second}\\only<3>{Third}\n\\end{frame}\n\\begin{frame}{End}\nDone\n\\end{frame}\n\\end{document}\n";
        std::fs::write(&main, source).unwrap();
        let manager = BuildManager::new();
        let deck = compile(&manager, &main);
        assert!(deck.success, "{:?}", deck.diagnostics);
        let request = BuildRequest { variant: Variant::Handout, ..request_for(&main, None) };
        let handout = finish(manager.start(request));
        assert!(handout.success, "{:?}", handout.diagnostics);
        let pdf = handout.pdf.unwrap();
        assert_eq!(pdf.file_name().unwrap(), "talk-handout.pdf");
        assert_eq!(pdf_text(&pdf).matches('\u{c}').count(), 2);
        // Beamer shows every overlay on a handout's page.
        assert!(["First", "Second", "Third"].iter().all(|step| pdf_text(&pdf).contains(step)));
        assert_eq!(pdf_text(deck.pdf.as_ref().unwrap()).matches('\u{c}').count(), 4);
        assert_eq!(std::fs::read_to_string(&main).unwrap(), source);
        // The deck's next build keeps the handout.
        assert!(compile(&manager, &main).success);
        assert!(pdf.is_file());
    }

    /// Needs Node.js and a folder with Slidev installed, such as one made by
    /// `npm init slidev`: SLIDEV_MODULES=<folder>/node_modules
    /// cargo test -p build slidev_deck -- --ignored
    #[test]
    #[ignore]
    fn a_slidev_deck_builds_one_page_per_click_and_a_handout_per_slide() {
        let modules = PathBuf::from(std::env::var_os("SLIDEV_MODULES").expect("SLIDEV_MODULES names node_modules with Slidev"));
        let directory = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&modules, directory.path().join("node_modules")).unwrap();
        // A junction, as a symbolic link needs developer mode or an administrator.
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd").arg("/C").arg("mklink").arg("/J").arg(directory.path().join("node_modules")).arg(&modules).status().unwrap().success());
        std::fs::write(directory.path().join("package.json"), "{\"dependencies\": {\"@slidev/cli\": \"*\"}}").unwrap();
        let main = directory.path().join("slides.md");
        let source = "---\ntheme: default\ntitle: Talk\n---\n\n# One\n\n<!-- Not on the slide. -->\n\n---\n\n# Two\n\n<v-clicks>\n\n- a\n- b\n\n</v-clicks>\n\n---\nhide: true\n---\n\n# Hidden\n\n---\n\nNo title\n";
        std::fs::write(&main, source).unwrap();
        let outcome = finish(BuildManager::new().start(BuildRequest { engine: Engine::Slidev, ..request_for(&main, None) }));
        assert!(outcome.success, "{:?}", outcome.diagnostics);
        let text = pdf_text(outcome.pdf.as_ref().unwrap());
        // One, Two with no, one and two items, the untitled slide.
        assert_eq!(text.matches('\u{c}').count(), 5);
        assert!(!text.contains("Not on the slide") && !text.contains("Hidden"));
        let slides = crate::slidev::slides(&main, &|path| std::fs::read_to_string(path).ok());
        assert_eq!(slides.len(), 3);
        assert_eq!(slides[0].note, "Not on the slide.");

        let handout = finish(BuildManager::new().start(BuildRequest { engine: Engine::Slidev, variant: Variant::Handout, ..request_for(&main, None) }));
        assert!(handout.success, "{:?}", handout.diagnostics);
        assert!(handout.pdf.as_ref().unwrap().ends_with("slides-handout.pdf"));
        assert_eq!(pdf_text(handout.pdf.as_ref().unwrap()).matches('\u{c}').count(), 3);
        assert_eq!(std::fs::read_to_string(&main).unwrap(), source);
    }

    #[test]
    #[ignore]
    fn a_theme_in_a_shared_folder_is_found() {
        let directory = tempfile::tempdir().unwrap();
        let (deck, theme) = (directory.path().join("lecture-1"), directory.path().join("lecture-theme"));
        std::fs::create_dir_all(&deck).unwrap();
        std::fs::create_dir_all(&theme).unwrap();
        std::fs::write(theme.join("beamerthemeShared.sty"), "\\setbeamercolor{frametitle}{fg=red}\n\\newcommand{\\sharedmark}{From the shared theme}\n").unwrap();
        let main = deck.join("main.tex");
        std::fs::write(&main, "\\documentclass{beamer}\n\\usetheme{Shared}\n\\begin{document}\n\\begin{frame}{One}\n\\sharedmark\n\\end{frame}\n\\end{document}\n").unwrap();
        let manager = BuildManager::new();
        let alone = compile(&manager, &main);
        assert!(!alone.success, "the theme is only in the shared folder");
        let request = |frame| BuildRequest { root: deck.clone(), main: main.clone(), engine: Engine::PdfLatex, clean: false, frame, tex_folders: vec![theme.clone()], variant: Variant::Full };
        for frame in [None, None, Some(4)] {
            let outcome = match block_on_finish(manager.start(request(frame))) {
                Some(outcome) => outcome,
                None => panic!("the build did not finish"),
            };
            assert!(outcome.success, "{:?}", outcome.diagnostics);
            assert!(pdf_text(outcome.pdf.as_ref().unwrap()).contains("From the shared theme"));
        }
    }

    fn block_on_finish(mut events: mpsc::Receiver<BuildEvent>) -> Option<BuildOutcome> {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let mut outcome = None;
            while let Some(event) = events.recv().await {
                if let BuildEvent::Finished(finished) = event {
                    outcome = Some(finished);
                }
            }
            outcome
        })
    }

    /// Needs MacTeX and poppler: cargo test -p build direct_latex -- --ignored
    #[test]
    #[ignore]
    fn a_new_font_family_while_typing_stays_a_real_font() {
        let directory = tempfile::tempdir().unwrap();
        let main = directory.path().join("main.tex");
        let manager = BuildManager::new();
        let body = |extra: &str| format!("\\documentclass{{article}}\n\\begin{{document}}\nText {extra}\n\\end{{document}}\n");
        for edit in 0..3 {
            std::fs::write(&main, body(&format!("edit {edit}"))).unwrap();
            assert!(compile(&manager, &main).success);
        }
        assert!(directory.path().join(".build/pdftex.map").is_file());
        // A family outside the map, without a change of the preamble.
        std::fs::write(&main, body("{\\usefont{U}{msb}{m}{n}AB}")).unwrap();
        let outcome = compile(&manager, &main);
        assert!(outcome.success, "{:?}", outcome.diagnostics);
        let pdf = outcome.pdf.unwrap();
        assert!(!bitmap_fonts(&pdf));
        assert!(std::fs::read_to_string(directory.path().join(".build/pdftex.map")).unwrap().contains("msbm10"));
    }

    #[test]
    #[ignore]
    fn citations_still_go_through_bibtex() {
        let directory = tempfile::tempdir().unwrap();
        let main = directory.path().join("main.tex");
        let bib = directory.path().join("refs.bib");
        std::fs::write(&bib, "@book{knuth, title={The TeXbook}, author={Knuth, Donald}, year={1984}}\n@book{lamport, title={LaTeX}, author={Lamport, Leslie}, year={1994}}\n").unwrap();
        let manager = BuildManager::new();
        let body = |cites: &str, text: &str| format!("\\documentclass{{article}}\n\\begin{{document}}\n{text} {cites}\n\\bibliographystyle{{plain}}\n\\bibliography{{refs}}\n\\end{{document}}\n");
        std::fs::write(&main, body("\\cite{knuth}", "First")).unwrap();
        let outcome = compile(&manager, &main);
        assert!(outcome.success);
        let text = pdf_text(outcome.pdf.as_ref().unwrap());
        assert!(text.contains("[1]") && text.contains("TeXbook"), "{text}");
        // Typing without a new citation keeps it.
        for edit in 0..3 {
            std::fs::write(&main, body("\\cite{knuth}", &format!("Edit {edit}"))).unwrap();
            let outcome = compile(&manager, &main);
            assert!(pdf_text(outcome.pdf.as_ref().unwrap()).contains("TeXbook"));
        }
        // A new citation runs BibTeX again.
        std::fs::write(&main, body("\\cite{knuth} \\cite{lamport}", "More")).unwrap();
        let text = pdf_text(compile(&manager, &main).pdf.as_ref().unwrap());
        assert!(text.contains("Lamport") && !text.contains("[?]"), "{text}");
        // So does an edited .bib file.
        std::thread::sleep(Duration::from_millis(1100));
        std::fs::write(&bib, "@book{knuth, title={The METAFONTbook}, author={Knuth, Donald}, year={1986}}\n@book{lamport, title={LaTeX}, author={Lamport, Leslie}, year={1994}}\n").unwrap();
        let text = pdf_text(compile(&manager, &main).pdf.as_ref().unwrap());
        assert!(text.contains("METAFONTbook"), "{text}");
    }

    #[test]
    #[ignore]
    fn biblatex_goes_through_biber() {
        let directory = tempfile::tempdir().unwrap();
        let main = directory.path().join("main.tex");
        std::fs::write(directory.path().join("refs.bib"), "@book{knuth, title={The TeXbook}, author={Knuth, Donald}, year={1984}}\n@book{lamport, title={LaTeX}, author={Lamport, Leslie}, year={1994}}\n").unwrap();
        let manager = BuildManager::new();
        let body = |cites: &str| format!("\\documentclass{{article}}\n\\usepackage{{biblatex}}\n\\addbibresource{{refs.bib}}\n\\begin{{document}}\n{cites}\n\\printbibliography\n\\end{{document}}\n");
        std::fs::write(&main, body("\\cite{knuth}")).unwrap();
        assert!(pdf_text(compile(&manager, &main).pdf.as_ref().unwrap()).contains("TeXbook"));
        std::fs::write(&main, body("\\cite{knuth} \\cite{lamport}")).unwrap();
        let text = pdf_text(compile(&manager, &main).pdf.as_ref().unwrap());
        assert!(text.contains("Lamport"), "{text}");
    }

    #[test]
    #[ignore]
    fn a_glossary_and_a_nomenclature_get_filled() {
        let source = "\\documentclass{article}\n\\usepackage{glossaries}\n\\makeglossaries\n\\usepackage{nomencl}\n\\makenomenclature\n\
                      \\newglossaryentry{filler}{name=filler,description={made-up words}}\n\
                      \\begin{document}\nSome \\gls{filler}.\\nomenclature{$q$}{a made-up quantity}\n\\printglossaries\n\\printnomenclature\n\\end{document}\n";
        let manager = BuildManager::new();
        let directory = tempfile::tempdir().unwrap();
        let main = directory.path().join("main.tex");
        std::fs::write(&main, source).unwrap();
        // The first build, by latexmk, and one more, which LaTeX starts alone.
        for _ in 0..2 {
            let outcome = compile(&manager, &main);
            assert!(outcome.success);
            let text = pdf_text(outcome.pdf.as_ref().unwrap());
            assert!(text.contains("made-up words") && text.contains("a made-up quantity"), "{text}");
        }
    }

    /// One frame of a deck, with its overlays, its number in the deck and the
    /// references to other frames; its errors and SyncTeX name the main file.
    #[test]
    #[ignore]
    fn a_frame_builds_alone() {
        let directory = tempfile::tempdir().unwrap();
        let main = directory.path().canonicalize().unwrap().join("main.tex");
        let mut source = String::from("\\documentclass{beamer}\n\\setbeamertemplate{footline}[frame number]\n\\begin{document}\n");
        for slide in 0..20 {
            source.push_str(&format!("\\begin{{frame}}{{Slide {slide}}}\\label{{s{slide}}}\nSee \\ref{{s3}}.\\pause{{}} More.\n\\end{{frame}}\n"));
        }
        source.push_str("\\end{document}\n");
        std::fs::write(&main, &source).unwrap();
        let manager = BuildManager::new();
        let deck = compile(&manager, &main);
        assert!(deck.success && deck.frame.is_none());
        // Line 3 + 3 * 12 + 1 is inside the 13th frame.
        let outcome = compile_frame(&manager, &main, Some(40));
        let preview = outcome.frame.clone().expect("a frame build");
        assert_eq!(preview.lines, crate::FrameLines { first: 39, last: 41 });
        let text = pdf_text(outcome.pdf.as_ref().unwrap());
        assert_eq!(text.matches("Slide 12").count(), 2, "{text}");
        assert!(!text.contains("Slide 11") && text.contains("See 4") && text.contains("13 / 20"), "{text}");
        let synctex = synctex_inputs(outcome.synctex.as_ref().unwrap());
        assert!(synctex.contains("main-frame.tex"), "{synctex}");
        // Outside any frame, the whole deck.
        let outcome = compile_frame(&manager, &main, Some(0));
        assert!(outcome.frame.is_none() && pdf_text(outcome.pdf.as_ref().unwrap()).contains("Slide 19"));
        // An error inside the frame names the main file, through the deck's build.
        std::fs::write(&main, source.replace("Slide 12}", "Slide 12}\\fracc")).unwrap();
        let outcome = compile_frame(&manager, &main, Some(40));
        let error = outcome.diagnostics.iter().find(|diagnostic| diagnostic.severity == Severity::Error);
        assert!(!outcome.success && error.is_some_and(|error| error.file.as_deref() == Some(main.as_path())), "{:?}", outcome.diagnostics);
    }

    /// Beamer cuts off a slide silently; the warning lands on the frame.
    #[test]
    #[ignore]
    fn a_too_full_slide_is_named_once() {
        let directory = tempfile::tempdir().unwrap();
        let main = directory.path().canonicalize().unwrap().join("main.tex");
        let items: String = (0..40).map(|item| format!("\\item<{}-> n{item}", 1 + item / 20)).collect();
        std::fs::write(&main, format!("\\documentclass{{beamer}}\n\\begin{{document}}\n\\begin{{frame}}{{Fine}}\nShort.\n\\end{{frame}}\n\\begin{{frame}}{{Full}}\n\\begin{{itemize}}\n{items}\n\\end{{itemize}}\n\\end{{frame}}\n\\end{{document}}\n")).unwrap();
        let outcome = compile(&BuildManager::new(), &main);
        assert!(outcome.success);
        let full: Vec<&Diagnostic> = outcome.diagnostics.iter().filter(|diagnostic| diagnostic.message.starts_with("The slide runs")).collect();
        assert_eq!(full.len(), 1, "{:?}", outcome.diagnostics);
        assert_eq!(full[0].line, Some(6));
        assert_eq!(explain::explain(full[0]).unwrap().title, "The slide is too full");
    }

    /// `lstlisting` in a frame without [fragile] would keep TeX busy forever.
    #[test]
    #[ignore]
    fn code_on_a_slide_without_fragile_is_named_before_tex_runs() {
        let directory = tempfile::tempdir().unwrap();
        let main = directory.path().canonicalize().unwrap().join("main.tex");
        std::fs::write(&main, "\\documentclass{beamer}\n\\usepackage{listings}\n\\begin{document}\n\\begin{frame}{Code}\n\\begin{lstlisting}\nx = {1}\n\\end{lstlisting}\n\\end{frame}\n\\end{document}\n").unwrap();
        let started = Instant::now();
        let outcome = compile(&BuildManager::new(), &main);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(!outcome.success);
        assert_eq!(outcome.diagnostics.len(), 1, "{:?}", outcome.diagnostics);
        assert_eq!(outcome.diagnostics[0].line, Some(4));
        assert_eq!(explain::explain(&outcome.diagnostics[0]).unwrap().title, "Code on a slide needs [fragile]");
        let fixed = std::fs::read_to_string(&main).unwrap().replace("{frame}{Code}", "{frame}[fragile]{Code}");
        std::fs::write(&main, fixed).unwrap();
        assert!(compile(&BuildManager::new(), &main).success);
    }

    /// A lecture of 60 frames with steps and drawings: a full build after an
    /// edit, against the frame alone.
    #[test]
    #[ignore = "prints a timing, run with --ignored --nocapture"]
    fn deck_build_timing() {
        let directory = tempfile::tempdir().unwrap();
        let main = directory.path().canonicalize().unwrap().join("main.tex");
        let frames: String = (0..60)
            .map(|index| {
                let section = if index % 10 == 0 { format!("\\section{{Part {index}}}\n") } else { String::new() };
                format!("{section}\\begin{{frame}}{{Slide {index}}}\n\\begin{{itemize}}[<+->]\\item One $x^{index}$ \\item Two \\item Three\\end{{itemize}}\n\\begin{{tikzpicture}}\\draw (0,0) circle ({});\\end{{tikzpicture}}\n\\end{{frame}}\n", 1 + index % 3)
            })
            .collect();
        let deck = |extra: &str| format!("\\documentclass{{beamer}}\n\\usetheme{{Madrid}}\n\\usepackage{{tikz}}\n\\title{{Lecture}}\n\\begin{{document}}\n\\begin{{frame}}\\titlepage\\end{{frame}}\n\\begin{{frame}}{{Outline}}\\tableofcontents\\end{{frame}}\n{frames}{extra}\\end{{document}}\n");
        let manager = BuildManager::new();
        std::fs::write(&main, deck("")).unwrap();
        for _ in 0..3 {
            assert!(compile(&manager, &main).success);
        }
        let line = deck("").lines().position(|line| line.contains("Slide 30")).unwrap();
        for round in 0..3 {
            std::fs::write(&main, deck(&format!("% edit {round}\n"))).unwrap();
            let started = Instant::now();
            assert!(compile(&manager, &main).success);
            let full = started.elapsed();
            let started = Instant::now();
            let outcome = compile_frame(&manager, &main, Some(line));
            assert!(outcome.success && outcome.frame.is_some());
            assert!(std::fs::read_dir(directory.path().join(OUTPUT_DIRECTORY)).unwrap().flatten().any(|entry| entry.file_name().to_string_lossy().ends_with(".fmt")));
            println!("full {:.0} ms, frame {:.0} ms", full.as_secs_f64() * 1e3, started.elapsed().as_secs_f64() * 1e3);
        }
    }

    fn synctex_inputs(path: &Path) -> String {
        let output = std::process::Command::new("gunzip").arg("-c").arg(path).output().unwrap();
        String::from_utf8_lossy(&output.stdout).lines().filter(|line| line.starts_with("Input:")).collect::<Vec<_>>().join("\n")
    }
}
