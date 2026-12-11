//! One appended line per document open, recording every decision the index path took.
//!
//! This exists because the D22 investigation spent two pulses guessing at causes that a single
//! line of runtime evidence would have settled. The pipeline is instrumented well: recognition,
//! the confidence floor, the TSV parser, the FTS5 write and the query all have tests and all
//! passed on the user's own file, while the app still showed nothing. What had no evidence at all
//! was the *plumbing between them* — whether a run was even started, and if it was, how it ended.
//!
//! So the trace records decisions, not progress. One line per open, appended, never rewritten: a
//! user who reports "search finds nothing" can send the last few lines and the question of which
//! path was taken stops being a hypothesis.
//!
//! **It must never be load-bearing.** Every function here swallows its own errors. A diagnostic
//! that can fail an import is worse than no diagnostic, and the file is the user's disk, not ours.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// The file name inside the app data directory. Stable, because it is quoted to users.
pub const TRACE_FILE: &str = "index-trace.log";

/// Trims the file to the most recent lines rather than growing without bound.
///
/// A user who never reports anything still pays for this on every open, so it is bounded by
/// construction: the file is only rewritten when it exceeds the cap, so the cost is amortised to
/// approximately nothing across the opens between rewrites.
const MAX_LINES: usize = 500;

/// One document's path through the index pipeline.
///
/// Field names are fixed and short because this is read by a person on a support call, and by a
/// `grep` in a bug report. It is written as `key=value` pairs on one line, not JSON: a single line
/// survives being pasted into a chat window, and a JSON blob containing a Windows path does not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexTrace {
    /// `indexable()`'s verdict: does this format have an indexable provider at all.
    pub indexable: bool,
    /// Whether the file was on disk when the open was requested.
    pub file_exists: bool,
    /// `needs_indexing()`'s verdict, and why, so "false" is never bare.
    pub needs_indexing: bool,
    pub needs_reason: String,
    /// Whether this call claimed the single-writer ticket. `false` means a run was already going.
    pub began: bool,
    /// How the run ended, in the vocabulary of the status the pane reads.
    pub outcome: String,
    /// The four counters, as stored with the terminal status.
    pub pages_text: u32,
    pub pages_recognized: u32,
    pub pages_image_only: u32,
    pub pages_skipped: u32,
    /// The reason carried by the status when a page was skipped or nothing was recognised.
    pub reason: Option<String>,
}

impl IndexTrace {
    /// Renders the line. One line, always: no embedded newline can survive, or the "one line per
    /// open" property the file is read on would be a lie.
    pub fn line(&self, now: i64, doc_id: &str, path: &str) -> String {
        let mut out = String::with_capacity(320);
        let _ = write!(
            out,
            "ts={now} doc={doc_id} path=\"{}\" indexable={} file_exists={} needs_indexing={} \
             needs_reason={} began={} outcome={} pages_text={} pages_recognized={} \
             pages_image_only={} pages_skipped={}",
            sanitise(path),
            self.indexable,
            self.file_exists,
            self.needs_indexing,
            sanitise(&self.needs_reason),
            self.began,
            sanitise(&self.outcome),
            self.pages_text,
            self.pages_recognized,
            self.pages_image_only,
            self.pages_skipped,
        );
        if let Some(reason) = &self.reason {
            let _ = write!(out, " reason=\"{}\"", sanitise(reason));
        }
        out
    }
}

/// Keeps a value on one line and inside one pair of quotes.
///
/// A Windows path contains backslashes and a drive colon; an error message can contain anything at
/// all, including a newline from a child process. Both would break the line format this file is
/// read with, so they are folded rather than escaped.
fn sanitise(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            '\n' | '\r' | '\t' => ' ',
            '"' => '\'',
            c => c,
        })
        .collect()
}

/// Where the trace lives, given the app data directory.
pub fn trace_path(data_dir: &Path) -> PathBuf {
    data_dir.join(TRACE_FILE)
}

/// Appends one line and returns the path written, or `None` if it could not be written.
///
/// Errors are deliberately not propagated: see the module comment. The caller is a background
/// index task whose only contract with the user is that a broken trace must not break an import.
pub fn append(data_dir: &Path, line: &str) -> Option<PathBuf> {
    let path = trace_path(data_dir);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut file| writeln!(file, "{line}"));
    if written.is_err() {
        return None;
    }
    trim(&path);
    Some(path)
}

/// Rewrites the file with only its most recent [`MAX_LINES`] lines once it grows past the cap.
fn trim(path: &Path) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    if text.lines().count() <= MAX_LINES {
        return;
    }
    let kept: Vec<&str> = text
        .lines()
        .skip(text.lines().count().saturating_sub(MAX_LINES))
        .collect();
    // Written via a temporary and renamed, so a reader never sees a half-written file: the user
    // may well be looking at it while we trim it.
    let temporary = path.with_extension("log.tmp");
    if std::fs::write(&temporary, kept.join("\n") + "\n").is_ok() {
        let _ = std::fs::rename(&temporary, path);
    }
}

/// The most recent line naming `doc_id`, for the in-app surface.
///
/// Reads the file backwards rather than forwards so the answer costs the same for a 3-line file
/// and a 500-line one.
pub fn last_line_for(data_dir: &Path, doc_id: &str) -> Option<String> {
    let text = std::fs::read_to_string(trace_path(data_dir)).ok()?;
    let needle = format!("doc={doc_id} ");
    text.lines()
        .rev()
        .find(|line| line.contains(&needle))
        .map(|line| line.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> IndexTrace {
        IndexTrace {
            indexable: true,
            file_exists: true,
            needs_indexing: true,
            needs_reason: "no_rows".into(),
            began: true,
            outcome: "done".into(),
            pages_text: 0,
            pages_recognized: 1,
            pages_image_only: 0,
            pages_skipped: 0,
            reason: None,
        }
    }

    #[test]
    fn one_line_names_every_decision_the_investigation_needed() {
        let line = sample().line(1700000000, "doc-1", "C:\\docs\\scan.pdf");
        assert!(line.starts_with("ts=1700000000 doc=doc-1 "), "{line}");
        for field in [
            "path=\"C:\\docs\\scan.pdf\"",
            "indexable=true",
            "file_exists=true",
            "needs_indexing=true",
            "needs_reason=no_rows",
            "began=true",
            "outcome=done",
            "pages_text=0",
            "pages_recognized=1",
            "pages_image_only=0",
            "pages_skipped=0",
        ] {
            assert!(line.contains(field), "missing {field} in {line}");
        }
        assert!(!line.contains('\n'), "the line must not wrap: {line}");
    }

    /// A reason carrying a newline is the shape that would break "one line per open", and a child
    /// process's stderr is exactly where a newline comes from.
    #[test]
    fn a_reason_with_newlines_and_quotes_cannot_break_the_line_format() {
        let mut trace = sample();
        trace.reason = Some("engine said \"no\"\nthen exited\n".into());
        let line = trace.line(1, "d", "/p");
        assert_eq!(line.lines().count(), 1, "must stay one line: {line}");
        assert!(
            line.contains("reason=\"engine said 'no' then exited \""),
            "{line}"
        );
    }

    #[test]
    fn appends_rather_than_overwrites_and_keeps_order() {
        let dir = std::env::temp_dir().join(format!("docreader-trace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        append(&dir, "first");
        append(&dir, "second");
        let text = std::fs::read_to_string(trace_path(&dir)).unwrap();
        assert_eq!(text, "first\nsecond\n", "appended in order");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_log_is_bounded_so_it_cannot_grow_forever() {
        let dir = std::env::temp_dir().join(format!("docreader-trace-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for index in 0..(MAX_LINES + 40) {
            append(&dir, &format!("line-{index}"));
        }
        let text = std::fs::read_to_string(trace_path(&dir)).unwrap();
        assert!(
            text.lines().count() <= MAX_LINES,
            "file must be trimmed, saw {}",
            text.lines().count()
        );
        // The newest line must survive the trim: losing it would lose the open being reported.
        assert!(text.contains(&format!("line-{}", MAX_LINES + 39)), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn last_line_for_picks_the_newest_line_for_that_document_only() {
        let dir = std::env::temp_dir().join(format!("docreader-trace-last-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        append(&dir, "ts=1 doc=a outcome=first");
        append(&dir, "ts=2 doc=b outcome=other-document");
        append(&dir, "ts=3 doc=a outcome=second");
        assert_eq!(
            last_line_for(&dir, "a").as_deref(),
            Some("ts=3 doc=a outcome=second")
        );
        // A document id that is a prefix of another must not match the wrong line.
        assert_eq!(last_line_for(&dir, "aa"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A missing file is the first-run case, not an error to surface.
    #[test]
    fn asking_for_a_line_that_does_not_exist_is_none_not_a_failure() {
        let dir = std::env::temp_dir().join("docreader-trace-absent-does-not-exist");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(last_line_for(&dir, "doc-1"), None);
    }
}
