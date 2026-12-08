//! Slidev decks: Markdown slides that Slidev's own command line turns into a
//! PDF, one page per click. The rules for slides, titles and notes follow
//! Slidev's parser (`@slidev/parser`), so that pages and source agree.

use std::path::{Path, PathBuf};

/// One slide as Slidev sees it, with the lines of its source.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Slide {
    pub file: PathBuf,
    /// Zero-based lines of the slide in `file`, its frontmatter included.
    pub first: usize,
    pub last: usize,
    /// The first line with something on the slide, after its frontmatter.
    pub content: usize,
    /// Whether Slidev gives it a title, and so a bookmark in the PDF.
    pub titled: bool,
    /// The presenter notes: the comment that ends the slide.
    pub note: String,
}

/// A slide of one file before its frontmatter is applied.
struct Raw {
    first: usize,
    /// Exclusive.
    end: usize,
    content: usize,
    frontmatter: Vec<(String, String)>,
    titled: bool,
    note: String,
}

/// Whether `text` at `path` is a Slidev deck. Either its headmatter says so
/// with a key only Slidev knows, or a `package.json` beside it or up to three
/// folders above it uses Slidev and the file is the deck: `slides.md`, a file
/// the scripts name, or one that starts with frontmatter or splits slides.
/// A README, a changelog and the like stay plain Markdown.
pub fn is_slidev(path: &Path, text: &str) -> bool {
    if !matches!(path.extension().and_then(|extension| extension.to_str()), Some("md" | "markdown")) {
        return false;
    }
    let lines: Vec<&str> = text.lines().collect();
    let headmatter: Vec<(&str, &str)> = if lines.first().is_some_and(|line| line.trim_end() == "---") {
        lines[1..]
            .iter()
            .take_while(|line| line.trim_end() != "---")
            .filter(|line| !line.starts_with([' ', '\t', '#']))
            .filter_map(|line| line.split_once(':'))
            .map(|(key, value)| (key.trim(), value.trim().trim_matches(['"', '\''])))
            .collect()
    } else {
        Vec::new()
    };
    if headmatter.iter().any(|&(key, value)| slidev_key(key, value)) {
        return true;
    }
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem).to_ascii_lowercase();
    if ["readme", "changelog", "license", "contributing", "code_of_conduct", "security", "agents", "claude"].contains(&stem.as_str()) {
        return false;
    }
    let Some(scripts) = path.ancestors().skip(1).take(4).find_map(slidev_scripts) else {
        return false;
    };
    stem == "slides"
        || scripts.contains(name)
        || !headmatter.is_empty()
        || separates_slides(&lines)
}

/// A headmatter key that only Slidev gives meaning to. `theme` counts with a
/// Slidev theme only, since Pandoc's Beamer and reveal.js use the key too.
fn slidev_key(key: &str, value: &str) -> bool {
    const ONLY_SLIDEV: [&str; 16] = [
        "mdc",
        "highlighter",
        "lineNumbers",
        "drawings",
        "colorSchema",
        "aspectRatio",
        "canvasWidth",
        "exportFilename",
        "routerMode",
        "themeConfig",
        "seoMeta",
        "addons",
        "monaco",
        "twoslash",
        "selectable",
        "presenter",
    ];
    if ONLY_SLIDEV.contains(&key) {
        return true;
    }
    // "default" and "none" are themes of Pandoc, Quarto and Jekyll as well: a
    // paper with them stays a paper unless the folder is a Slidev project.
    key == "theme"
        && (["seriph", "apple-basic", "bricks", "shibainu"].contains(&value)
            || value.starts_with("slidev-theme-")
            || value.starts_with("@slidev/")
            || value.contains("/slidev-theme-")
            || value.starts_with("./")
            || value.starts_with("../"))
}

/// A line of three dashes outside code, as Slidev splits slides.
fn separates_slides(lines: &[&str]) -> bool {
    let mut fenced = false;
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
        } else if !fenced && index > 0 && line.trim_end() == "---" {
            return true;
        }
    }
    false
}

/// The scripts of a `package.json` in `folder` that uses Slidev, or None.
/// A deck is checked on each frame drawn, so the answer is kept for two
/// seconds; a new `package.json` counts soon after it appears.
fn slidev_scripts(folder: &Path) -> Option<String> {
    use std::{
        collections::HashMap,
        sync::{Mutex, OnceLock},
        time::{Duration, Instant},
    };
    static KNOWN: OnceLock<Mutex<HashMap<PathBuf, (Instant, Option<String>)>>> = OnceLock::new();
    let known = KNOWN.get_or_init(Default::default);
    if let Some((at, scripts)) = known.lock().ok()?.get(folder)
        && at.elapsed() < Duration::from_secs(2)
    {
        return scripts.clone();
    }
    let scripts = std::fs::read_to_string(folder.join("package.json")).ok().filter(|text| text.contains("\"@slidev/cli\"")).map(|text| {
        let start = text.find("\"scripts\"").unwrap_or(text.len());
        let end = text[start..].find('}').map_or(text.len(), |end| start + end);
        text[start..end].to_string()
    });
    let mut known = known.lock().ok()?;
    if known.len() > 256 {
        known.clear();
    }
    known.insert(folder.to_path_buf(), (Instant::now(), scripts.clone()));
    scripts
}

/// The slides of the deck at `main` in the order Slidev shows them: hidden
/// ones left out, `src:` imports followed.
pub fn slides(main: &Path, text_of: &dyn Fn(&Path) -> Option<String>) -> Vec<Slide> {
    let mut slides = Vec::new();
    load(main, None, text_of, &mut Vec::new(), &mut slides);
    slides
}

fn load(file: &Path, range: Option<&str>, text_of: &dyn Fn(&Path) -> Option<String>, chain: &mut Vec<PathBuf>, slides: &mut Vec<Slide>) {
    let Some(text) = text_of(file) else {
        return;
    };
    let raws = split(&text);
    chain.push(file.to_path_buf());
    for index in pick(raws.len(), range) {
        let raw = &raws[index - 1];
        let key = |name: &str| raw.frontmatter.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str());
        let truthy = |name: &str| key(name).is_some_and(|value| !matches!(value, "" | "false" | "no" | "off" | "0" | "null" | "~"));
        if truthy("hide") || truthy("disabled") {
            continue;
        }
        if let Some(source) = key("src").filter(|source| !source.is_empty()) {
            let (path, range) = source.split_once('#').map_or((source, None), |(path, range)| (path, Some(range)));
            let target = normalize(&file.parent().unwrap_or(Path::new("")).join(path.trim_start_matches('/')));
            if !chain.contains(&target) {
                load(&target, range, text_of, chain, slides);
            }
            continue;
        }
        let titled = raw.titled || key("title").or_else(|| key("name")).is_some_and(|title| !title.is_empty());
        slides.push(Slide { file: file.to_path_buf(), first: raw.first, last: raw.end.saturating_sub(1).max(raw.first), content: raw.content, titled, note: raw.note.clone() });
    }
    chain.pop();
}

/// `a/./b/../c` as `a/c`, so that an imported file compares equal to the open one.
fn normalize(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normal.pop();
            }
            other => normal.push(other),
        }
    }
    normal
}

/// Slidev's range syntax for imports: `2`, `1,3-4`, `5-`, `all`, `none`.
fn pick(total: usize, range: Option<&str>) -> Vec<usize> {
    let range = range.map(str::trim).unwrap_or("");
    if range.is_empty() || range == "all" || range == "*" {
        return (1..=total).collect();
    }
    if range == "none" {
        return Vec::new();
    }
    let mut picked = Vec::new();
    for part in range.split([',', ';']) {
        match part.split_once('-') {
            None => picked.extend(part.trim().parse::<usize>().ok()),
            Some((start, end)) => {
                let start = start.trim().parse::<usize>().unwrap_or(1);
                let end = end.trim().parse::<usize>().unwrap_or(total);
                picked.extend(start..=end);
            }
        }
    }
    picked.retain(|index| (1..=total).contains(index));
    picked.sort_unstable();
    picked.dedup();
    picked
}

/// The lines of each slide in one file, the end exclusive, with the
/// frontmatter of a slide counted in.
pub(crate) fn split_lines(text: &str) -> Vec<(usize, usize)> {
    split(text).into_iter().map(|raw| (raw.first, raw.end)).collect()
}

/// The first line after the frontmatter that opens at `first`, or `first`
/// for a slide without one.
pub(crate) fn content_line(text: &str, first: usize) -> usize {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.get(first).is_none_or(|line| line.trim_end() != "---") {
        return first;
    }
    (first + 1..lines.len()).find(|&index| lines[index].trim_end() == "---").map_or(first, |close| close + 1)
}

/// Splits one file into slides, as `parseSync` of `@slidev/parser` does.
fn split(text: &str) -> Vec<Raw> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<&str> = text.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).collect();
    let mut raws = Vec::new();
    let mut start = 0;
    let mut in_comment = false;
    let slice = |start: &mut usize, end: usize, raws: &mut Vec<Raw>| {
        if *start != end {
            raws.push(parse_slide(&lines, *start, end));
        }
        *start = end + 1;
    };
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index].trim_end();
        if in_comment {
            in_comment = comment_state(line, true);
        } else if line.starts_with("---") {
            slice(&mut start, index, &mut raws);
            let next = lines.get(index + 1).is_some_and(|next| !next.trim().is_empty());
            if line.as_bytes().get(3) != Some(&b'-') && next {
                start = index;
                index += 1;
                while index < lines.len() && lines[index].trim_end() != "---" {
                    index += 1;
                }
            }
        } else if let Some(fence) = fence(line) {
            if let Some(close) = (index + 1..lines.len()).find(|&next| lines[next].starts_with(fence)) {
                index = close;
            }
        } else {
            in_comment = comment_state(line, false);
        }
        index += 1;
    }
    if start < lines.len() {
        slice(&mut start, lines.len(), &mut raws);
    }
    raws
}

/// The opening of a code block, which hides `---` from the split.
fn fence(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let spaces = line.len() - line.trim_start_matches(' ').len();
    let tilde = spaces <= 3 && line[spaces..].starts_with("~~~");
    if !trimmed.starts_with("```") && !tilde {
        return None;
    }
    let indent = line.len() - trimmed.len();
    let mark = trimmed.as_bytes()[0];
    let run = trimmed.bytes().take_while(|&byte| byte == mark).count();
    Some(&line[..indent + run])
}

/// Whether an HTML comment is still open after `line`.
fn comment_state(line: &str, mut open: bool) -> bool {
    let mut rest = line;
    loop {
        if open {
            match rest.find("-->") {
                Some(end) => {
                    open = false;
                    rest = &rest[end + 3..];
                }
                None => return true,
            }
        } else {
            let Some(start) = rest.find("<!--") else {
                return false;
            };
            match rest[start + 4..].find("-->") {
                Some(end) => rest = &rest[start + 4 + end + 3..],
                None => return true,
            }
        }
    }
}

fn parse_slide(lines: &[&str], first: usize, end: usize) -> Raw {
    let body = &lines[first..end];
    // Frontmatter between `---` lines, or a ```yaml block at the top.
    let mut frontmatter = Vec::new();
    let mut content_from = 0;
    if body.first().is_some_and(|line| line.starts_with("---"))
        && let Some(close) = body.iter().skip(1).position(|line| line.starts_with("---"))
    {
        let yaml = &body[1..=close];
        if !yaml.first().is_some_and(|line| line.trim_start().starts_with("<!--")) {
            frontmatter = keys(yaml);
        }
        content_from = close + 2;
    } else if let Some(open) = body.iter().position(|line| !line.trim().is_empty())
        && matches!(body[open].trim_start().strip_prefix("```"), Some(rest) if rest.starts_with("yaml") || rest.starts_with("yml"))
        && let Some(close) = body.iter().skip(open + 1).position(|line| line.contains("```"))
    {
        frontmatter = keys(&body[open + 1..open + 1 + close]);
        content_from = open + close + 2;
    }
    let content = body.get(content_from..).unwrap_or_default().join("\n");
    let content = content.trim();
    // The notes: a comment that ends the slide.
    let mut note = String::new();
    let mut shown = content;
    if let Some(start) = content.rfind("<!--")
        && let Some(inner) = content[start + 4..].strip_suffix("-->")
    {
        note = inner.trim().to_string();
        shown = content[..start].trim();
    }
    let start = body.iter().skip(content_from).position(|line| !line.trim().is_empty()).map_or(first, |offset| first + content_from + offset);
    Raw { first, end, content: start.min(end.saturating_sub(1).max(first)), frontmatter, titled: has_heading(shown), note }
}

/// Top-level `key: value` pairs of the frontmatter, all Slidev needs here.
fn keys(yaml: &[&str]) -> Vec<(String, String)> {
    yaml.iter()
        .filter(|line| !line.starts_with([' ', '\t', '#', '-']))
        .filter_map(|line| line.split_once(':'))
        .map(|(key, value)| {
            let value = value.split(" #").next().unwrap_or("").trim().trim_matches(['"', '\'']);
            (key.trim().to_string(), value.to_string())
        })
        .collect()
}

/// A Markdown heading outside code blocks: `# ` up to `###### `, with text.
fn has_heading(content: &str) -> bool {
    let mut in_code = false;
    for line in content.lines() {
        if line.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let hashes = line.bytes().take_while(|&byte| byte == b'#').count();
        if hashes > 0 && line[hashes..].starts_with(' ') {
            return !line[hashes + 1..].trim().is_empty();
        }
    }
    false
}

/// The slide shown on each of `count` pages. A PDF with clicks has a page
/// per step; its bookmarks, one per titled slide, point to the last step.
/// An untitled slide gets one page.
pub fn page_slides(slides: &[Slide], bookmarks: &[usize], count: usize) -> Vec<usize> {
    if slides.is_empty() {
        return Vec::new();
    }
    let titled = slides.iter().filter(|slide| slide.titled).count();
    if titled != bookmarks.len() {
        return (0..count).map(|page| page.min(slides.len() - 1)).collect();
    }
    let mut bookmarks = bookmarks.iter().copied();
    let mut pages = Vec::with_capacity(count);
    for (index, slide) in slides.iter().enumerate() {
        let last = if slide.titled { bookmarks.next().unwrap_or(pages.len()) } else { pages.len() };
        // The pages after the last titled slide go to the last slide.
        let last = if index + 1 == slides.len() { count.saturating_sub(1).max(last) } else { last };
        while pages.len() <= last && pages.len() < count {
            pages.push(index);
        }
    }
    while pages.len() < count {
        pages.push(slides.len() - 1);
    }
    pages
}

/// Where Slidev's command line is: the project's own install first, as
/// `npm init slidev` makes it, then a global one.
pub fn command(main: &Path) -> Option<(PathBuf, Vec<String>)> {
    for folder in main.ancestors().skip(1) {
        let script = folder.join("node_modules/@slidev/cli/bin/slidev.mjs");
        if script.is_file() {
            let node = crate::find_tool("node")?;
            return Some((node, vec![script.to_string_lossy().into_owned()]));
        }
    }
    crate::find_tool("slidev").map(|slidev| (slidev, Vec::new()))
}

/// The folder whose `package.json` a Slidev deck installs into.
pub fn project_folder(main: &Path) -> Option<PathBuf> {
    main.ancestors().skip(1).take(4).find(|folder| folder.join("package.json").is_file()).map(Path::to_path_buf)
}

/// An installed Chrome, Edge or Chromium, which spares Slidev the download
/// of a browser of its own.
pub fn browser() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "macos") {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        for app in ["Google Chrome.app/Contents/MacOS/Google Chrome", "Microsoft Edge.app/Contents/MacOS/Microsoft Edge", "Chromium.app/Contents/MacOS/Chromium", "Brave Browser.app/Contents/MacOS/Brave Browser"] {
            candidates.push(Path::new("/Applications").join(app));
            if let Some(home) = &home {
                candidates.push(home.join("Applications").join(app));
            }
        }
    } else if cfg!(windows) {
        for variable in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(folder) = std::env::var_os(variable).map(PathBuf::from) {
                candidates.push(folder.join("Google\\Chrome\\Application\\chrome.exe"));
                candidates.push(folder.join("Microsoft\\Edge\\Application\\msedge.exe"));
            }
        }
    } else {
        for name in ["google-chrome", "chromium", "chromium-browser", "microsoft-edge"] {
            candidates.extend(crate::find_tool(name));
        }
    }
    candidates.into_iter().find(|path| path.is_file())
}

/// The start of the message when Playwright is missing from the project.
pub const NEEDS_PLAYWRIGHT: &str = "Slidev needs playwright-chromium to make a PDF of the slides.";
/// The start of the message when the project has no Slidev yet.
pub const NEEDS_INSTALL: &str = "Slidev is not installed in this project yet. npm puts it into the folder node_modules, about 550 MB.";
/// The start of the message when there is no Node.js.
pub const NEEDS_NODE: &str = "Slidev needs Node.js 22 or newer, from nodejs.org.";

/// Slidev's complaints, as diagnostics: an error names the deck, and a
/// missing Playwright says so in a way the editor can offer to fix.
pub fn parse(output: &str, main: &Path) -> Vec<crate::Diagnostic> {
    let mut diagnostics = Vec::new();
    let error = |message: String| crate::Diagnostic { file: Some(main.to_path_buf()), severity: crate::Severity::Error, message, ..Default::default() };
    if output.contains("playwright-chromium") && output.contains("install") {
        return vec![crate::Diagnostic { severity: crate::Severity::Error, message: NEEDS_PLAYWRIGHT.to_string(), ..Default::default() }];
    }
    let lines: Vec<&str> = output.lines().map(str::trim).collect();
    for (index, line) in lines.iter().enumerate() {
        // Slidev draws a slide with an unknown layout in the default one.
        if let Some(name) = line.strip_prefix("Unknown layout \"").and_then(|rest| rest.split_once('"')).map(|(name, _)| name) {
            let text = std::fs::read_to_string(main).unwrap_or_default();
            let at = text.lines().position(|line| line.split_once(':').is_some_and(|(key, value)| key.trim() == "layout" && value.trim().trim_matches(['"', '\'']) == name));
            let message = format!("There is no layout \"{name}\", so the slide uses the default one.");
            if !diagnostics.iter().any(|known: &crate::Diagnostic| known.message == message) {
                diagnostics.push(crate::Diagnostic { file: Some(main.to_path_buf()), line: at.map(|at| at + 1), severity: crate::Severity::Warning, message, ..Default::default() });
            }
            continue;
        }
        // Vite puts the time before its lines. A slide that does not compile
        // still leaves Slidev a PDF, with an empty page, and exit code 0.
        let vite = ["[vite] Internal server error: ", "Pre-transform error: "].iter().find_map(|marker| line.find(marker).map(|at| &line[at + marker.len()..]));
        let message = vite.or_else(|| line.strip_prefix("Error: ")).or_else(|| line.strip_prefix("error ")).or_else(|| line.strip_prefix("SyntaxError: "));
        let Some(message) = message.filter(|message| !message.is_empty()) else {
            continue;
        };
        let mut diagnostic = error(message.to_string());
        let frame = &lines[index + 1..lines.len().min(index + 12)];
        if vite.is_some()
            && let Some((file, line)) = frame.iter().take(3).find_map(|line| line.strip_prefix("File: ")).and_then(|place| locate(place, frame, &|path| std::fs::read_to_string(path).ok()))
        {
            diagnostic.file = Some(file);
            diagnostic.line = Some(line);
        }
        if !diagnostics.iter().any(|known: &crate::Diagnostic| known.message == diagnostic.message && known.file == diagnostic.file && known.line == diagnostic.line) {
            diagnostics.push(diagnostic);
        }
    }
    diagnostics
}

/// The place in the deck behind Vite's `File: <deck>__slidev_<n>.md:<line>:<column>`.
/// `n` counts the deck's slides from zero. The line Vite shows in its code
/// frame is looked for in that slide, else the slide's content start is given.
fn locate(place: &str, frame: &[&str], text_of: &dyn Fn(&Path) -> Option<String>) -> Option<(PathBuf, usize)> {
    let (deck, rest) = place.rsplit_once("__slidev_")?;
    let (slide, rest) = rest.split_once(".md:")?;
    let generated = rest.split(':').next()?.parse::<usize>().ok()?;
    let deck = PathBuf::from(deck);
    let text = text_of(&deck)?;
    let raw = split(&text).into_iter().nth(slide.parse().ok()?)?;
    let lines: Vec<&str> = text.split('\n').map(|line| line.trim_end_matches('\r')).collect();
    // The code frame: `5  |  <div class="broken"`.
    let shown = frame.iter().find_map(|line| {
        let (number, code) = line.split_once('|')?;
        (number.trim().parse::<usize>().ok()? == generated).then(|| code.trim())
    });
    let line = shown
        .filter(|code| !code.is_empty())
        .and_then(|code| (raw.first..raw.end.min(lines.len())).find(|&line| lines[line].trim() == code))
        .unwrap_or(raw.content.max(raw.first));
    Some((deck, line + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck(text: &str) -> Vec<Slide> {
        let text = text.to_string();
        slides(Path::new("/talk/slides.md"), &|path| (path == Path::new("/talk/slides.md")).then(|| text.clone()))
    }

    #[test]
    fn slides_split_like_slidev_splits_them() {
        let text = "---\ntheme: default\ntitle: Talk\n---\n\n# One\n\n<!-- first note -->\n\n---\nlayout: center\n---\n\nNo title here\n\n```md\n---\n# not a heading\n```\n\n<!-- not a note -->\n\nend\n\n---\n\n## Two\n\n<!--\nsecond\nnote\n-->\n";
        let slides = deck(text);
        assert_eq!(slides.len(), 3);
        assert_eq!((slides[0].first, slides[0].last, slides[0].titled, slides[0].note.as_str()), (0, 8, true, "first note"));
        assert_eq!((slides[1].first, slides[1].titled, slides[1].note.as_str()), (9, false, ""));
        assert_eq!((slides[2].titled, slides[2].note.as_str()), (true, "second\nnote"));
    }

    #[test]
    fn hidden_slides_and_comments_with_dashes_are_skipped() {
        let text = "# A\n\n---\nhide: true\n---\n\n# Hidden\n\n---\n\n<!--\n---\n-->\nB\n\n---\ndisabled: false\n---\n\n# C\n";
        let slides = deck(text);
        assert_eq!(slides.iter().map(|slide| slide.titled).collect::<Vec<_>>(), [true, false, true]);
        assert_eq!(slides[1].note, "");
    }

    #[test]
    fn a_half_typed_comment_is_no_note() {
        for end in ["<!-->", "<!--->", "<!---->"] {
            let slides = deck(&format!("# A\n\n{end}\n"));
            assert_eq!(slides[0].note, "", "{end}");
        }
    }

    #[test]
    fn imports_bring_their_slides() {
        let main = "# Main\n\n---\nsrc: ./part.md#2\n---\n\n---\n\n# Last\n";
        let part = "# P1\n\n---\n\n# P2\n<!-- from the part -->\n";
        // Joined paths use `\` on Windows.
        let slides = slides(Path::new("/t/slides.md"), &|path| match path.to_string_lossy().replace('\\', "/").as_str() {
            "/t/slides.md" => Some(main.to_string()),
            "/t/part.md" => Some(part.to_string()),
            _ => None,
        });
        assert_eq!(slides.len(), 3);
        assert_eq!(slides[1].note, "from the part");
        assert_eq!(slides[1].file, Path::new("/t").join("part.md"));
    }

    #[test]
    fn pages_follow_the_bookmarks_of_titled_slides() {
        let slide = |titled| Slide { titled, ..Default::default() };
        // Title (1 page), clicks (4), untitled (1), code (2), end (1).
        let slides = [slide(true), slide(true), slide(false), slide(true), slide(true)];
        assert_eq!(page_slides(&slides, &[0, 4, 6, 7], 8), [0, 1, 1, 1, 1, 2, 3, 4]);
        // Without bookmarks, one page per slide.
        assert_eq!(page_slides(&slides, &[], 5), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn a_deck_is_known_by_its_theme_or_its_package() {
        let nowhere = Path::new("/nowhere/a.md");
        assert!(is_slidev(nowhere, "---\ntheme: seriph\n---\n# A\n"));
        assert!(is_slidev(nowhere, "---\ntheme: 'slidev-theme-academic'\n---\n"));
        assert!(is_slidev(nowhere, "---\ntitle: Talk\nmdc: true\n---\n"));
        assert!(is_slidev(nowhere, "---\ntheme: ./my-theme\n---\n"));
        // Jekyll, Hugo, Pandoc's Beamer and reveal.js use these keys too.
        assert!(!is_slidev(nowhere, "---\nlayout: post\ntitle: A\n---\n# A\n"));
        assert!(!is_slidev(nowhere, "---\ntitle: Talk\ntheme: Warsaw\n---\n# A\n"));
        assert!(!is_slidev(nowhere, "---\ntheme: black\ntransition: fade\n---\n"));
        assert!(!is_slidev(nowhere, "# Notes\n\n---\n\nmore\n"));
        // An indented or commented key belongs to something else.
        assert!(!is_slidev(nowhere, "---\nsite:\n  theme: seriph\n# mdc: true\n---\n"));
        assert!(!is_slidev(Path::new("/nowhere/a.tex"), "---\ntheme: seriph\n---\n"));

        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("package.json"), "{\"scripts\": {\"talk\": \"slidev talk.md\"}, \"dependencies\": {\"@slidev/cli\": \"^53\"}}").unwrap();
        std::fs::create_dir(folder.path().join("pages")).unwrap();
        // The deck itself, by its name, by the scripts or by its slides.
        assert!(is_slidev(&folder.path().join("slides.md"), "# A\n"));
        assert!(is_slidev(&folder.path().join("talk.md"), "# A\n"));
        assert!(is_slidev(&folder.path().join("pages/intro.md"), "# A\n\n---\n\n# B\n"));
        assert!(is_slidev(&folder.path().join("pages/part.md"), "---\nlayout: center\n---\n# A\n"));
        // Other Markdown in the project stays Markdown.
        assert!(!is_slidev(&folder.path().join("README.md"), "# Talk\n\n---\n\nHow to run it\n"));
        assert!(!is_slidev(&folder.path().join("notes.md"), "# Ideas\n\n```\n---\n```\n"));
        // Without Slidev in the package, a slides.md is plain Markdown.
        let other = tempfile::tempdir().unwrap();
        std::fs::write(other.path().join("package.json"), "{\"dependencies\": {\"vite\": \"*\"}}").unwrap();
        assert!(!is_slidev(&other.path().join("slides.md"), "# A\n\n---\n\n# B\n"));
    }

    #[test]
    fn import_ranges_read_like_slidev_reads_them() {
        assert_eq!(pick(5, None), [1, 2, 3, 4, 5]);
        assert_eq!(pick(5, Some("2,4-")), [2, 4, 5]);
        assert_eq!(pick(5, Some("none")), Vec::<usize>::new());
        assert_eq!(pick(3, Some("3;1-2;9")), [1, 2, 3]);
    }

    #[test]
    fn a_slide_that_does_not_compile_is_an_error_at_its_line() {
        let deck = "---\ntheme: default\n---\n\n# A\n\n---\nhide: true\n---\n\n# B\n\n---\n\n# C\n\nText\n\n<div class=\"broken\"\n";
        let output = "11:27:24 PM [vite] (client) Pre-transform error: Element is missing end tag.\n  Plugin: vite:vue\n  File: /t/slides.md__slidev_2.md:5:1\n  4  |  <p>Text</p>\n  5  |  <div class=\"broken\"\n     |   ^\n11:27:24 PM [vite] Internal server error: Element is missing end tag.\n";
        let text_of = |path: &Path| (path == Path::new("/t/slides.md")).then(|| deck.to_string());
        let frame: Vec<&str> = output.lines().skip(1).map(str::trim).collect();
        assert_eq!(locate("/t/slides.md__slidev_2.md:5:1", &frame, &text_of), Some((PathBuf::from("/t/slides.md"), 19)));
        // A line not in the slide gives the slide's start.
        assert_eq!(locate("/t/slides.md__slidev_2.md:9:1", &frame, &text_of), Some((PathBuf::from("/t/slides.md"), 15)));
        let diagnostics = parse(output, Path::new("/nowhere/slides.md"));
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].message, "Element is missing end tag.");
        assert_eq!(diagnostics[0].severity, crate::Severity::Error);
        let layout = parse("Unknown layout \"nope\". Available layouts are:\n    404   center\n", Path::new("/nowhere/slides.md"));
        assert_eq!(layout.len(), 1);
        assert_eq!(layout[0].severity, crate::Severity::Warning);
        assert!(layout[0].message.contains("\"nope\""));
    }
}
