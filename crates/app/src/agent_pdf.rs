//! What an agent sees of the built PDF: the text of a page, a cheap check of
//! its text boxes against the page and each other, or a small picture. Every
//! answer is plain text. Nothing here runs unless the agent asks, and the
//! PDFium worker lives only as long as the answer.

use std::path::PathBuf;

use pdf::{PageRequest, PdfEvent, PdfWorker, Rect};
use gpui::AppContext as _;
use serde_json::{Value, json};

use super::{Workspace, addon_host};

const TEXT_CHARS: usize = 6_000;
const IMAGE_WIDTH: u32 = 700;
const PROBLEMS: usize = 20;
/// Points a box may stick out of the page before it counts.
const BLEED: f32 = 1.0;

impl Workspace {
    /// The PDF the last build made, for `answer`.
    pub(super) fn agent_pdf_path(&self) -> Option<PathBuf> {
        self.last_pdf.clone()
    }
}

/// `{"cmd":"pdf","page":n,"mode":"text"|"boxes"|"image","max_chars":n}`.
pub(super) async fn answer(pdf: Option<PathBuf>, command: &Value, cx: &mut gpui::AsyncApp) -> Result<Value, String> {
    let page = command.get("page").and_then(Value::as_u64).unwrap_or(1).max(1) as usize;
    let mode = command.get("mode").and_then(Value::as_str).unwrap_or("text");
    if !matches!(mode, "text" | "boxes" | "image") {
        return Err(format!("unknown mode `{mode}`; use text, boxes or image"));
    }
    let max_chars = command.get("max_chars").and_then(Value::as_u64).map_or(TEXT_CHARS, |max| (max as usize).clamp(200, 50_000));
    let pdf = pdf.filter(|pdf| pdf.exists()).ok_or("There is no built PDF yet. Build the project first.")?;
    let (worker, mut events) = cx.background_spawn(async move { PdfWorker::spawn(&crate::pdf_view::library_directory()) }).await?;
    worker.open(0, pdf);
    let sizes = loop {
        match events.recv().await {
            Some(PdfEvent::Loaded { pages, .. }) => break pages,
            Some(PdfEvent::Failed { message, .. }) => return Err(message),
            Some(_) => {}
            None => return Err("The PDF could not be read.".to_string()),
        }
    };
    let count = sizes.len();
    let index = page - 1;
    if index >= count {
        return Err(format!("The PDF has {count} page{}; page {page} does not exist.", if count == 1 { "" } else { "s" }));
    }
    if mode == "image" {
        worker.render(0, vec![PageRequest { page: index, width_px: IMAGE_WIDTH, recolor: None }]);
        let (height, bgra) = loop {
            match events.recv().await {
                Some(PdfEvent::Rendered { height_px, bgra, .. }) => break (height_px, bgra),
                Some(PdfEvent::Failed { message, .. }) => return Err(message),
                Some(_) => {}
                None => return Err("The PDF could not be drawn.".to_string()),
            }
        };
        let path = cx.background_spawn(async move { addon_host::save_png(IMAGE_WIDTH, height, bgra, page) }).await?;
        return Ok(json!({ "path": path.display().to_string(), "text": format!("Page {page} of {count}, {IMAGE_WIDTH}x{height} px.") }));
    }
    worker.content(0, index);
    let content = loop {
        match events.recv().await {
            Some(PdfEvent::PageContent { content, .. }) => break content,
            Some(PdfEvent::Failed { message, .. }) => return Err(message),
            Some(_) => {}
            None => return Err("The PDF could not be read.".to_string()),
        }
    };
    let body = if mode == "text" {
        let text: String = content.chars.iter().map(|char| char.ch).filter(|ch| *ch != '\r').collect();
        let text = text.trim();
        let mut body = format!("Page {page} of {count}.\n");
        if text.is_empty() {
            body.push_str("(no text on this page)");
        } else if text.chars().count() > max_chars {
            body.extend(text.chars().take(max_chars));
            body.push_str(&format!("\n[cut at {max_chars} characters of {}; raise max_chars for more]", text.chars().count()));
        } else {
            body.push_str(text);
        }
        body
    } else {
        let (width, height) = sizes[index];
        let boxes = line_boxes(content.chars.iter().filter(|char| char.rect.right > char.rect.left).map(|char| (char.ch, char.rect)));
        let problems = box_problems(&boxes, width, height);
        if problems.is_empty() {
            format!("Page {page} of {count}: ok, {} text boxes inside the page, none overlapping.", boxes.len())
        } else {
            let shown = problems.len().min(PROBLEMS);
            let mut body = format!("Page {page} of {count}: {} problem(s), page {width:.0}x{height:.0} pt.\n{}", problems.len(), problems[..shown].join("\n"));
            if problems.len() > shown {
                body.push_str(&format!("\n[{} more]", problems.len() - shown));
            }
            body
        }
    };
    Ok(json!({ "text": body }))
}

/// A run of text on one line, with the box around it and its first words.
struct Line {
    rect: Rect,
    text: String,
}

/// Joins characters into the boxes of lines: a break, a jump back or up, or a
/// wide gap (another column) starts a new one.
fn line_boxes(chars: impl Iterator<Item = (char, Rect)>) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    for (ch, rect) in chars {
        let middle = (rect.top + rect.bottom) / 2.0;
        match lines.last_mut() {
            Some(line) if ch != '\n' && middle >= line.rect.top && middle <= line.rect.bottom && rect.left >= line.rect.right - 20.0 && rect.left - line.rect.right < 20.0 => {
                line.rect = Rect { left: line.rect.left.min(rect.left), top: line.rect.top.min(rect.top), right: line.rect.right.max(rect.right), bottom: line.rect.bottom.max(rect.bottom) };
                if line.text.chars().count() < 24 {
                    line.text.push(ch);
                }
            }
            _ if ch.is_whitespace() => {}
            _ => lines.push(Line { rect, text: ch.to_string() }),
        }
    }
    lines
}

fn box_problems(lines: &[Line], width: f32, height: f32) -> Vec<String> {
    let mut problems = Vec::new();
    for line in lines {
        let rect = line.rect;
        let (left, top, right, bottom) = (-rect.left, -rect.top, rect.right - width, rect.bottom - height);
        if left > BLEED || top > BLEED || right > BLEED || bottom > BLEED {
            let sides: Vec<String> = [("left", left), ("top", top), ("right", right), ("bottom", bottom)].iter().filter(|(_, by)| *by > BLEED).map(|(side, by)| format!("{side} by {by:.0}")).collect();
            problems.push(format!("outside {} at {:.0},{:.0}: \"{}\"", sides.join(", "), rect.left, rect.top, line.text));
        }
    }
    for (first, a) in lines.iter().enumerate() {
        for b in &lines[first + 1..] {
            let overlap_x = a.rect.right.min(b.rect.right) - a.rect.left.max(b.rect.left);
            let overlap_y = a.rect.bottom.min(b.rect.bottom) - a.rect.top.max(b.rect.top);
            if overlap_x <= 0.0 || overlap_y <= 0.0 {
                continue;
            }
            let area = |rect: &Rect| (rect.right - rect.left) * (rect.bottom - rect.top);
            if overlap_x * overlap_y > 0.25 * area(&a.rect).min(area(&b.rect)) {
                problems.push(format!("overlap at {:.0},{:.0}: \"{}\" and \"{}\"", a.rect.left.max(b.rect.left), a.rect.top.max(b.rect.top), a.text, b.text));
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, left: f32, top: f32) -> Vec<(char, Rect)> {
        text.chars().enumerate().map(|(i, ch)| (ch, Rect { left: left + i as f32 * 5.0, top, right: left + i as f32 * 5.0 + 5.0, bottom: top + 10.0 })).collect()
    }

    #[test]
    fn finds_overflow_and_overlap() {
        let mut chars = word("fine", 10.0, 10.0);
        chars.extend(word("wide", 590.0, 30.0));
        chars.extend(word("over", 12.0, 14.0));
        let lines = line_boxes(chars.into_iter());
        let problems = box_problems(&lines, 600.0, 800.0);
        assert!(problems.iter().any(|problem| problem.starts_with("outside right")));
        assert!(problems.iter().any(|problem| problem.starts_with("overlap")));
        assert!(box_problems(&line_boxes(word("fine", 10.0, 10.0).into_iter()), 600.0, 800.0).is_empty());
    }
}
