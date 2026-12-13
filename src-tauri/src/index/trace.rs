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
    /// What the recognition engine resolved to, when this run could have used it.
    ///
    /// D29: the failing builds said "no OCR language pack is bundled for `eng`" and named no
    /// path, so locating the directory the check had looked in required guessing — twice.
    pub engine: Option<String>,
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
        if let Some(engine) = &self.engine {
            let _ = write!(out, " engine=\"{}\"", sanitise(engine));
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

/// Appends one line and returns the path written, or the reason it could not be written.
///
/// The error is *returned* rather than only logged, because this app has no visible stderr: a
/// Windows GUI launch discards it. D27 is the cost of the previous signature, which returned
/// `Option` and dropped the error, so a trace that never wrote anything was indistinguishable
/// from a trace that had nothing to say. The caller is still free to ignore the result — a
/// broken diagnostic must not break an import — but it can no longer be *lost*.
pub fn try_append(data_dir: &Path, line: &str) -> Result<PathBuf, TraceError> {
    let path = trace_path(data_dir);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| TraceError {
            path: path.clone(),
            source,
        })?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|source| TraceError {
            path: path.clone(),
            source,
        })?;
    writeln!(file, "{line}").map_err(|source| TraceError {
        path: path.clone(),
        source,
    })?;
    // The line is on disk before the trim, so a failure to trim cannot lose it.
    drop(file);
    trim(&path);
    Ok(path)
}

/// A trace write that failed, naming both the file and the reason.
///
/// `Display` is written for the user's eyes rather than a developer's: it is shown verbatim in
/// the search pane, next to the "no trace yet" message it replaces.
#[derive(Debug)]
pub struct TraceError {
    pub path: PathBuf,
    pub source: std::io::Error,
}

impl std::fmt::Display for TraceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the index trace could not be written to {}: {}",
            self.path.display(),
            self.source
        )
    }
}

/// Appends one line, discarding the failure.
///
/// Kept for callers whose only contract is "do not break the import". Anything that can surface
/// the error to the user must call [`try_append`] instead.
pub fn append(data_dir: &Path, line: &str) -> Option<PathBuf> {
    try_append(data_dir, line).ok()
}

/// What the trace path decided, for the pane to render.
///
/// Three states, not two, because "no line" and "the trace is broken" are the same absence to a
/// reader and must not be the same message to the user. D27 was reported as "no trace yet" while
/// the truth was "nothing has ever been written", and the pane could not tell the difference.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum IndexTraceReport {
    /// The most recent line for this document.
    Line { line: String },
    /// The trace is being written and simply has no line for this document yet.
    NoLine,
    /// The trace could not be written. `error` names the file and the reason, and is shown as-is.
    Failed { error: String },
}

/// The last trace write failure, shared with the commands that report it.
///
/// Held in managed state because the write happens on a detached blocking worker while the pane
/// asks on the IPC thread; a return value cannot cross that gap, and stderr is invisible to a
/// Windows GUI user. Defaults to healthy so a fresh process says "no line yet" and not "failed".
#[derive(Debug, Default)]
pub struct TraceHealth {
    last_failure: std::sync::Mutex<Option<String>>,
}

impl TraceHealth {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a failure, replacing any previous one.
    ///
    /// A poisoned lock is ignored rather than propagated: the health record exists to explain a
    /// broken trace, so it must not be able to become a second way to break one.
    pub fn record_failure(&self, error: &TraceError) {
        self.record_failure_message(error.to_string());
    }

    /// Records a failure that has no [] because there was nowhere to even attempt the
    /// write — an unresolvable app data directory. Same slot, so the pane reports it the same way.
    pub fn record_failure_message(&self, message: String) {
        if let Ok(mut slot) = self.last_failure.lock() {
            *slot = Some(message);
        }
    }

    /// Clears the failure after a write that succeeded, so a one-off error does not outlive it.
    pub fn record_success(&self) {
        if let Ok(mut slot) = self.last_failure.lock() {
            *slot = None;
        }
    }

    pub fn last_failure(&self) -> Option<String> {
        self.last_failure.lock().ok().and_then(|slot| slot.clone())
    }
}

/// Records that the trace could not be written because there is no directory to write it in.
///
/// Separate from [`TraceHealth::record_failure`] because there is no [`TraceError`] to pass: the
/// failure happened before any file was chosen. Kept as a function rather than inlined at the call
/// site so the branch is reachable from a test -- an inlined version is only reviewed, never run.
pub fn record_missing_dir(health: Option<&TraceHealth>, error: &dyn std::fmt::Display) {
    if let Some(health) = health {
        health.record_failure_message(format!(
            "the app data directory could not be resolved, so the index trace cannot be written:              {error}"
        ));
    }
}

/// `src/api/invoke.ts` mirrors the wire shape by hand.
///
/// The three literals below are the contract: `kind` is the discriminant and the payload keys are
/// exactly what the TS union names. Nothing else checks this — a `rename_all` change or a variant
/// rename would compile on both sides and fail only at runtime, as an undefined property in the
/// pane. Asserted here so the two languages cannot drift apart quietly.
#[test]
fn the_wire_shape_is_the_one_the_pane_reads() {
    let line = serde_json::to_value(IndexTraceReport::Line {
        line: "OUTCOME=INDEXED".into(),
    })
    .unwrap();
    assert_eq!(
        line,
        serde_json::json!({ "kind": "line", "line": "OUTCOME=INDEXED" })
    );

    let no_line = serde_json::to_value(IndexTraceReport::NoLine).unwrap();
    assert_eq!(no_line, serde_json::json!({ "kind": "noLine" }));

    let failed = serde_json::to_value(IndexTraceReport::Failed {
        error: "could not be written".into(),
    })
    .unwrap();
    assert_eq!(
        failed,
        serde_json::json!({ "kind": "failed", "error": "could not be written" })
    );
}

/// The message from a caught panic, as one line.
///
/// `Any` carries either a `&str` (from `panic!("literal")`) or a `String` (from a formatted
/// panic), so both are read; anything else is still reported rather than dropped.
pub fn panic_detail(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "a panic carrying no message".to_string()
    }
}

/// Why a guarded task produced no result.
///
/// Two variants, not one, because they point the reader at different places: a missing managed
/// state is a build defect, while a panic is a bug in the run. The trace records them under
/// different outcomes so neither can be mistaken for the other (D27).
#[derive(Debug, PartialEq, Eq)]
pub enum StateGap {
    /// Managed state the task needs was never registered.
    Missing(String),
    /// The body panicked; the field is the panic's message.
    Panicked(String),
}

impl std::fmt::Display for StateGap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing(detail) => write!(f, "{detail}"),
            Self::Panicked(detail) => write!(f, "the task panicked: {detail}"),
        }
    }
}

/// Runs `body`, turning a panic into a message instead of losing the whole task.
///
/// A panic in a detached `spawn_blocking` worker is swallowed by the runtime: the join handle is
/// dropped, so nobody observes it and the symptom is a run that simply never happened. D27 was
/// exactly that shape — `state::<Arc<OcrEngine>>()` panicked on a type mismatch before the first
/// trace line, so there was no trace, no index, and no error anywhere.
pub fn guard<F, T, E>(body: F) -> Result<T, StateGap>
where
    F: FnOnce() -> Result<T, E>,
    E: Into<StateGap>,
{
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)) {
        Ok(result) => result.map_err(Into::into),
        Err(payload) => Err(StateGap::Panicked(panic_detail(payload.as_ref()))),
    }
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
            engine: None,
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

    /// D27(a). A write that cannot happen must say so, naming the file and the reason.
    ///
    /// The defect was not that the write failed; it was that the failure returned `None` and was
    /// discarded, so "the trace is broken" rendered as "no trace yet". This asserts the message
    /// exists and is specific, which is what the pane now shows verbatim.
    ///
    /// Forced with a file where a directory must be: `create_dir_all` then fails with a real
    /// OS error on every platform, without depending on permissions the test runner might have.
    #[test]
    fn a_write_that_cannot_happen_names_the_file_and_the_reason() {
        let root =
            std::env::temp_dir().join(format!("docreader-trace-fail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let blocker = root.join("blocked");
        std::fs::write(&blocker, b"not a directory").unwrap();

        let error = try_append(&blocker, "ts=1 doc=a outcome=done")
            .expect_err("a file cannot be used as the app data directory");

        assert_eq!(
            error.path,
            blocker.join(TRACE_FILE),
            "names the file it meant to write"
        );
        assert!(
            !error.source.to_string().is_empty(),
            "carries the OS reason"
        );
        let shown = error.to_string();
        assert!(shown.contains("could not be written to"), "{shown}");
        assert!(shown.contains("index-trace.log"), "names the file: {shown}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The health record is what makes the failure reach the pane, so it must hold it and clear it.
    #[test]
    fn health_keeps_the_failure_until_a_write_succeeds() {
        let health = TraceHealth::new();
        assert_eq!(health.last_failure(), None, "a fresh process is not failed");

        let error = TraceError {
            path: PathBuf::from("C:\\x\\index-trace.log"),
            source: std::io::Error::new(std::io::ErrorKind::PermissionDenied, "Access is denied."),
        };
        health.record_failure(&error);
        let held = health.last_failure().expect("a failure must be retained");
        assert!(held.contains("Access is denied."), "{held}");

        // A later success clears it: a stale failure would misreport a now-working trace.
        health.record_success();
        assert_eq!(health.last_failure(), None);
    }

    /// A failure with no file to blame still reaches the pane.
    ///
    /// When `app_data_dir()` cannot be resolved there is no path to write, so no `TraceError` exists
    /// to carry the reason. If that were left out, the pane would report "no trace yet" for a
    /// machine where no trace can ever be written — the same silent absence D27 was.
    #[test]
    fn a_failure_with_no_path_is_still_reported() {
        let health = TraceHealth::new();
        record_missing_dir(Some(&health), &"the base directory is unavailable");
        let held = health
            .last_failure()
            .expect("a pathless failure must be retained");
        assert!(held.contains("could not be resolved"), "{held}");
        assert!(held.contains("base directory is unavailable"), "{held}");

        // It shares the slot, so one later success clears it exactly like any other failure.
        health.record_success();
        assert_eq!(health.last_failure(), None);
    }

    /// With no health record managed, the same path must not panic.
    ///
    /// This is the shape that matters in a partially-built app: a failing trace must never be what
    /// takes the worker down, so the `None` case is asserted rather than assumed.
    #[test]
    fn a_failure_with_no_health_record_is_dropped_not_raised() {
        record_missing_dir(None, &"the base directory is unavailable");
    }

    /// D27(c). A panic is reported, not swallowed, and the message is readable.
    #[test]
    fn a_panicking_task_reports_instead_of_vanishing() {
        let gap: StateGap = guard(|| -> Result<(), StateGap> {
            panic!("state() called before manage() for Arc<OcrEngine>")
        })
        .expect_err("a panicking body must not report success");
        let StateGap::Panicked(ref detail) = gap else {
            panic!("a panic must not be reported as a missing state: {gap:?}");
        };
        assert!(
            detail.contains("state() called before manage()"),
            "{detail}"
        );

        // The happy path is unaffected: a guard that broke normal runs would be worse than none.
        assert_eq!(guard(|| Ok::<_, StateGap>(7)), Ok(7));
    }

    /// A panic carrying a `String` (a formatted one) is reported too, not flattened to a default.
    #[test]
    fn a_formatted_panic_message_survives_the_guard() {
        let which = "Arc<OcrEngine>";
        let gap = guard(|| -> Result<(), StateGap> { panic!("state not managed for {}", which) })
            .unwrap_err();
        assert!(gap.to_string().contains("Arc<OcrEngine>"), "{gap}");
    }

    /// The two cause shapes stay distinguishable, because they send the reader to different places.
    ///
    /// A missing managed state is a build defect; a panic is a bug in the run. Collapsing them into
    /// one message is what would let "the task never began" be read as "the task failed".
    #[test]
    fn a_missing_state_and_a_panic_are_reported_as_different_causes() {
        // The *same* detail on both sides on purpose: if the payload differed, the test would pass
        // on the difference in the text alone and prove nothing about the variant. The only thing
        // that can separate these two messages is the cause.
        const DETAIL: &str = "Arc<OcrEngine>";
        let missing: StateGap = guard(|| Err::<(), _>(StateGap::Missing(DETAIL.into())))
            .expect_err("a missing state must not report success");
        let panicked = guard(|| -> Result<(), StateGap> { panic!("{DETAIL}") }).unwrap_err();

        assert!(
            matches!(missing, StateGap::Missing(_)),
            "the missing-state cause must survive: {missing:?}"
        );
        assert!(
            matches!(panicked, StateGap::Panicked(_)),
            "the panic cause must survive: {panicked:?}"
        );
        assert_ne!(
            missing.to_string(),
            panicked.to_string(),
            "with the same detail, the two causes must still be told apart"
        );
    }
}
