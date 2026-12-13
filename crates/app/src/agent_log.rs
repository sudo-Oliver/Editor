//! The trail of what an agent changed: one JSON line per applied or
//! suggested patch in `<project>/.editor/agent-log.jsonl`, so that a person
//! can say later what changed, why, and on which sources.

use std::{
    io::Write,
    path::{Path, PathBuf},
    time::SystemTime,
};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// At this size the log is full: the person archives or removes it.
pub(super) const MAX_BYTES: u64 = 5 * 1024 * 1024;
const EXCERPT_CHARS: usize = 300;

pub(super) fn log_path(root: &Path) -> PathBuf {
    root.join(".editor").join("agent-log.jsonl")
}

/// `2026-12-13T09:05:01Z` from the clock, without a date crate.
pub(super) fn timestamp(time: SystemTime) -> String {
    let seconds = time.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let (days, rest) = ((seconds / 86_400) as i64, seconds % 86_400);
    // Civil date from days since 1970 (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

fn digest(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn excerpt(text: &str) -> String {
    text.chars().take(EXCERPT_CHARS).collect()
}

/// What the agent said about a patch. `reason` must not be empty.
#[derive(Debug)]
pub(super) struct Why {
    pub reason: String,
    pub sources: Vec<String>,
    pub answers: Option<String>,
}

impl Why {
    pub(super) fn from_command(command: &Value) -> Result<Why, String> {
        let reason = command.get("reason").and_then(Value::as_str).map(str::trim).unwrap_or("");
        if reason.is_empty() {
            return Err("`reason` is missing. Say in one or two sentences why this change, and give `sources` (cite keys, sec: or lines: addresses) that justify it. Nothing changed.".to_string());
        }
        let sources = command.get("sources").and_then(Value::as_array).map(|list| list.iter().filter_map(Value::as_str).map(|source| source.trim().to_string()).filter(|source| !source.is_empty()).collect()).unwrap_or_default();
        let answers = command.get("answers").and_then(Value::as_str).map(str::trim).filter(|answers| !answers.is_empty()).map(str::to_string);
        Ok(Why { reason: reason.to_string(), sources, answers })
    }
}

/// One log line, without the newline.
#[allow(clippy::too_many_arguments)]
pub(super) fn line(time: &str, target: &str, mode: &str, suggest: bool, why: &Why, gone: usize, added: usize, old: &str, new: &str) -> String {
    json!({
        "time": time,
        "tool": "patch_unit",
        "target": target,
        "mode": mode,
        "suggest": suggest,
        "reason": why.reason,
        "sources": why.sources,
        "answers": why.answers,
        "lines_removed": gone,
        "lines_added": added,
        "sha256_old": digest(old),
        "sha256_new": digest(new),
        "before": excerpt(old),
        "after": excerpt(new),
    })
    .to_string()
}

/// Appends one line. Fails (and the patch with it) when the log cannot be
/// written or is full.
pub(super) fn append(root: &Path, line: &str) -> Result<(), String> {
    let path = log_path(root);
    let size = std::fs::metadata(&path).map_or(0, |meta| meta.len());
    if size + line.len() as u64 + 1 > MAX_BYTES {
        return Err(format!("The agent log {} is full (5 MB). Archive or remove it, then patch again. Nothing changed.", path.display()));
    }
    let failed = |error: std::io::Error| format!("Cannot write the agent log {}: {error}. An edit without a log entry is refused. Nothing changed.", path.display());
    std::fs::create_dir_all(path.parent().unwrap_or(root)).map_err(failed)?;
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(failed)?;
    file.write_all(format!("{line}\n").as_bytes()).map_err(failed)
}

/// The newest entries, one compact line each, newest first.
pub(super) fn recent(root: &Path, limit: usize, target: Option<&str>) -> String {
    let Ok(body) = std::fs::read_to_string(log_path(root)) else {
        return "no agent log yet".to_string();
    };
    let lines: Vec<String> = body
        .lines()
        .rev()
        .filter_map(|raw| serde_json::from_str::<Value>(raw).ok())
        .filter(|entry| target.is_none_or(|wanted| entry["target"].as_str().is_some_and(|target| target.contains(wanted))))
        .take(limit)
        .map(|entry| compact(&entry))
        .collect();
    if lines.is_empty() { "no matching entries".to_string() } else { lines.join("\n") }
}

fn compact(entry: &Value) -> String {
    let get = |key: &str| entry[key].as_str().unwrap_or("");
    let mode = if entry["suggest"].as_bool().unwrap_or(false) { format!("{} (suggested)", get("mode")) } else { get("mode").to_string() };
    let mut out = format!("{} {} {} -- {}", get("time"), mode, get("target"), get("reason"));
    let sources: Vec<&str> = entry["sources"].as_array().map(|list| list.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if !sources.is_empty() {
        out.push_str(&format!(" [sources: {}]", sources.join(", ")));
    }
    if let Some(answers) = entry["answers"].as_str() {
        out.push_str(&format!(" [answers: {answers}]"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn timestamps_are_utc_iso() {
        assert_eq!(timestamp(SystemTime::UNIX_EPOCH), "1970-01-01T00:00:00Z");
        assert_eq!(timestamp(SystemTime::UNIX_EPOCH + Duration::from_secs(1_709_210_096)), "2024-02-29T12:34:56Z");
        assert_eq!(timestamp(SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_761_599)), "2026-12-31T23:59:59Z");
    }

    #[test]
    fn a_patch_needs_a_reason() {
        assert!(Why::from_command(&json!({})).unwrap_err().contains("`reason`"));
        assert!(Why::from_command(&json!({ "reason": "  " })).is_err());
        let why = Why::from_command(&json!({ "reason": "fixes a claim", "sources": ["smith2020", " "], "answers": "c1" })).unwrap();
        assert_eq!(why.sources, vec!["smith2020"]);
        assert_eq!(why.answers.as_deref(), Some("c1"));
    }

    #[test]
    fn a_line_holds_the_trail() {
        let why = Why { reason: "r".into(), sources: vec!["k".into()], answers: None };
        let old = "o".repeat(400);
        let value: Value = serde_json::from_str(&line("t", "sec:a.tex#X", "replace", true, &why, 2, 3, &old, "new")).unwrap();
        assert_eq!(value["before"].as_str().unwrap().len(), 300);
        assert_eq!(value["after"], "new");
        assert_eq!(value["sha256_new"], digest("new"));
        assert_eq!(value["sha256_old"].as_str().unwrap().len(), 64);
        assert_eq!(value["lines_added"], 3);
        assert!(value["answers"].is_null());
    }

    #[test]
    fn the_log_appends_reads_and_is_bounded() {
        let root = tempfile::tempdir().unwrap();
        let why = Why { reason: "why".into(), sources: vec!["a".into(), "b".into()], answers: Some("c2".into()) };
        append(root.path(), &line("2026-01-01T00:00:00Z", "lines:m.tex:1-2", "replace", false, &why, 1, 1, "x", "y")).unwrap();
        append(root.path(), &line("2026-01-01T00:00:01Z", "sec:n.tex#S", "append", true, &why, 0, 1, "", "z")).unwrap();
        let shown = recent(root.path(), 10, None);
        assert_eq!(shown.lines().count(), 2);
        assert!(shown.starts_with("2026-01-01T00:00:01Z append (suggested) sec:n.tex#S -- why [sources: a, b] [answers: c2]"));
        assert_eq!(recent(root.path(), 10, Some("m.tex")).lines().count(), 1);
        assert_eq!(recent(root.path(), 1, None).lines().count(), 1);
        let path = log_path(root.path());
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().set_len(MAX_BYTES).unwrap();
        assert!(append(root.path(), "{}").unwrap_err().contains("full"));
    }
}
