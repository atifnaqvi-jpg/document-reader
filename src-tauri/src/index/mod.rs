//! Background full-text indexing into the FTS5 `Search` table (P1-D6).
//!
//! Indexing a 500-page PDF means 500 extractions and 500 rows. Both of those are
//! decisions this module owns:
//!
//! * Pages are extracted and inserted in **batches**, so memory is bounded by the
//!   batch (not the document) and the writes share one transaction per batch.
//! * The whole thing runs on a blocking worker and reports progress, because a
//!   500-page index must not look like a hang.
//!
//! The loop itself is free of PDFium and Tauri: it takes an extraction callback and a
//! progress callback, so its behaviour — batching, cancellation, partial failure — is
//! unit-testable without the native library or an app handle. The command layer wires
//! those callbacks to PDFium and to `index://progress` events.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::db::{app_state, search, Db};
use crate::model::AppError;

pub mod app;
pub mod trace;

/// Pages extracted per batch. Bounds peak memory: at this size the text held at once
/// is tens of kilobytes even for a dense page, and a 500-page document is 16
/// transactions instead of one per page.
pub const PAGES_PER_BATCH: u32 = 32;

/// Progress payload for the `index://progress` event (P1-D6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexProgress {
    pub doc_id: String,
    pub done: u32,
    pub total: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IndexState {
    Running,
    Done,
    Failed,
}

impl std::fmt::Display for IndexState {
    /// The same lowercase word the serde representation uses, so a trace line and the JSON the
    /// pane receives cannot disagree about what a state is called.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            IndexState::Running => "running",
            IndexState::Done => "done",
            IndexState::Failed => "failed",
        };
        f.write_str(name)
    }
}

/// Payload of the `index://status` event: which document, and how its run ended.
///
/// The document id is here rather than on [`IndexStatus`] for two reasons: the status is also stored
/// in `AppState` under a key that already names the document, and a pane must be able to ignore a
/// terminal event for a document it is not showing. A bare status would have to be trusted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexStatusEvent {
    pub doc_id: String,
    pub status: IndexStatus,
}

/// Status written to `AppState` under [`status_key`], so the viewer still knows a
/// document is indexing after a pane remount (P1-D6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexStatus {
    pub state: IndexState,
    pub done: u32,
    pub total: u32,
    /// Pages that were read from their own text layer.
    ///
    /// `Option`, not a bare count, because it is what separates the two meanings of "every
    /// recognition counter is zero": every page had a text layer (correctly silent), or nothing was
    /// counted at all (D20's silence). `None` is a record written before this field existed, and the
    /// pane treats it as unknown rather than guessing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pages_text: Option<u32>,
    /// Pages indexed by on-device recognition (P3.5).
    ///
    /// Stored with the status rather than only returned, because the summary is consumed by whoever
    /// started the run and then dropped — the auto-index path discards it. Without this, the counts
    /// that explain an empty search result would be unreachable from the UI after a remount, which
    /// is the P3.4 shape of a surface nothing can see (D-C7).
    #[serde(default)]
    pub pages_recognized: u32,
    /// Pages with no text layer and nothing recognisable (P3.5 D-C4).
    #[serde(default)]
    pub pages_image_only: u32,
    /// Pages that failed extraction or recognition.
    #[serde(default)]
    pub pages_skipped: u32,
    /// Why the pages that had no text layer had nothing to read (P3.5 D-C4, D20).
    ///
    /// Stored beside the counts for the same reason the counts are stored: the run's summary is
    /// dropped by the auto-index path, so a reason that lived only in the return value could never
    /// reach the pane after a remount.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_only_reason: Option<String>,
    /// Why the pages that failed were skipped, as `<code>: <message>` (D20).
    ///
    /// Stored for the same reason the counts are: the summary is dropped by the auto-index path, so
    /// a reason living only in the return value could never reach the pane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped_reason: Option<String>,
    /// Set when recognition could not run because the document's language is not bundled (ruled
    /// Q3). A string rather than a bool so the message can name the language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language_unavailable: Option<String>,
    /// What happened on each page, in page order (P3.8.5).
    ///
    /// Carried here because the summary is dropped by the auto-index path, and the frontend
    /// evaluates "is this page image-only?" per page rather than from the document totals.
    /// Absent on records written before this field existed and on statuses with no outcomes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub page_outcomes: Vec<PageOutcome>,
}

/// AppState key holding [`IndexStatus`] JSON.
pub fn status_key(doc_id: &str) -> String {
    format!("index_status:{doc_id}")
}

/// AppState key holding the `content_hash` that was current when the index completed.
/// Written only on success, so an interrupted index is detected as stale and redone.
pub fn hash_key(doc_id: &str) -> String {
    format!("index_hash:{doc_id}")
}

/// AppState key holding the recognised-text layer copy written for a document (P3.8.4).
pub fn layer_key(doc_id: &str) -> String {
    format!("ocr_layer:{doc_id}")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LayerPointer {
    path: String,
    hash: Option<String>,
}

/// The layered copy for `doc_id`, if it was built for the current content and still exists.
pub fn stored_layer_path(
    db: &Db,
    doc_id: &str,
    content_hash: Option<&str>,
) -> Result<Option<String>, AppError> {
    let Some(raw) = db.with(|connection| app_state::get(connection, &layer_key(doc_id)))? else {
        return Ok(None);
    };
    let Ok(pointer) = serde_json::from_str::<LayerPointer>(&raw) else {
        return Ok(None);
    };
    if pointer.hash.as_deref() != content_hash {
        return Ok(None);
    }
    if !std::path::Path::new(&pointer.path).is_file() {
        return Ok(None);
    }
    Ok(Some(pointer.path))
}

/// Records the layered copy written for `doc_id` at the content hash it was built from.
pub fn record_layer_path(
    db: &Db,
    doc_id: &str,
    content_hash: Option<&str>,
    path: &str,
) -> Result<(), AppError> {
    let pointer = LayerPointer {
        path: path.to_string(),
        hash: content_hash.map(str::to_string),
    };
    let raw = serde_json::to_string(&pointer)
        .map_err(|error| AppError::Other(format!("could not record the layer pointer: {error}")))?;
    db.with(|connection| app_state::set(connection, &layer_key(doc_id), &raw))
}

/// What one page contributed to the index (P3.5 D-C7).
///
/// Three outcomes that were previously all just a `String`, and collapsing any two of them is the
/// defect D-C7 exists to prevent. A page that had a text layer, a page recognition read successfully,
/// and a page recognition found nothing on are three different facts about the document, and the
/// summary reports them separately so the UI can say which happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageText {
    /// The page's own text layer, through the provider.
    Text(String),
    /// The page had no text layer, and on-device recognition produced this.
    Recognized(String),
    /// The page had no text layer and recognition found nothing indexable. Row 13 of the design's
    /// acceptance table: this is a *successful* answer, not a failure — it must never be counted as
    /// one, and never silently.
    ///
    /// `reason` is why, when the engine could say: words it read but could not trust, or nothing it
    /// could find at all. `None` covers the paths where nothing ran (no engine configured, a
    /// non-PDF), which is also a fact worth distinguishing from a blank page.
    ImageOnly { reason: Option<String> },
}

impl PageText {
    /// True when this outcome came from the recognition engine rather than a text layer.
    ///
    /// Used to report progress per *page*: a batch is 32 pages, and a scanned page costs seconds of
    /// recognition, so reporting only at the batch boundary leaves the bar frozen for minutes on a
    /// short scan. Measured 2026-12-09: an 8-page scan emitted exactly one event, at the very end,
    /// which is why no progress bar ever appeared for the user who reported D20.
    pub fn used_recognition(&self) -> bool {
        matches!(self, Self::Recognized(_)) || matches!(self, Self::ImageOnly { reason: Some(_) })
    }
}

impl From<String> for PageText {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

/// Applies the per-page outcome to the summary and, when there is text, to the batch.
///
/// Extracted so the loop body has one branch instead of five, and so the counting rule is testable
/// without driving a whole index run.
fn absorb_page(
    outcome: PageText,
    page: u32,
    batch: &mut Vec<(u32, String)>,
    summary: &mut IndexSummary,
) {
    match outcome {
        PageText::Text(text) => {
            summary.page_outcomes.push(PageOutcome::TextLayer { page });
            batch.push((page, text));
            summary.pages_text += 1;
        }
        PageText::Recognized(text) => {
            summary.page_outcomes.push(PageOutcome::Recognised { page });
            batch.push((page, text));
            summary.pages_recognized += 1;
        }
        PageText::ImageOnly { reason } => {
            let (words_seen, best_confidence) = reason
                .as_deref()
                .map(parse_below_floor_counts)
                .unwrap_or((None, None));
            summary.page_outcomes.push(PageOutcome::Nothing {
                page,
                reason: reason.clone(),
                words_seen,
                best_confidence,
            });
            summary.pages_image_only += 1;
            if summary.image_only_reason.is_none() {
                summary.image_only_reason = reason;
            }
        }
    }
}

/// What happened on one page, kept per page rather than only as a document total.
///
/// **The totals are not enough to act on.** `image_only_reason` carries the *first* image-only
/// page's reason, so a document whose pages failed in two different ways reports one of them and
/// silently drops the rest — eight pages of a mixed scan become one sentence about page 0. That is
/// the same collapse D20 was: the fact existed and the surface flattened it.
///
/// D21 is why this exists. The report was "searching Passport returns No matches" with nothing
/// else; from that alone it is impossible to tell which page failed, whether the engine saw zero
/// words or low-confidence words, or whether recognition ran at all. One record per page makes the
/// report answerable without a debugger, and the detail it carries is what separates "the ink was
/// never segmented" from "the ink was read and then rejected" — a distinction that changes the fix
/// entirely.
/// Pulls the word count and best confidence out of a below-floor reason sentence.
///
/// The reason is built by `extract_page_for_index` as "text recognition read {words} word(s) but
/// none reached the {floor}% confidence floor (best {best}%)". Parsing a sentence back into numbers
/// is not pretty, and it is the honest option available here: the numbers are already computed where
/// the engine's output is parsed, and threading them through `PageText` would widen a type whose
/// meaning is deliberately "text or nothing". The parse is total — an unrecognised shape yields
/// `None` rather than a zero, because a zero would read as a measured "no words" and that is the one
/// distinction this record exists to preserve.
pub(crate) fn parse_below_floor_counts(reason: &str) -> (Option<u32>, Option<u32>) {
    let number_before = |marker: &str| -> Option<u32> {
        let index = reason.find(marker)?;
        reason[..index].split_whitespace().next_back()?.parse().ok()
    };
    let best = reason
        .find("(best ")
        .and_then(|start| reason[start + 6..].split('%').next())
        .and_then(|digits| digits.trim().parse().ok());
    (number_before("word(s)"), best)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum PageOutcome {
    /// Read from the page's own text layer. Recognition never ran.
    TextLayer { page: u32 },
    /// No text layer; recognition produced indexable text.
    Recognised { page: u32 },
    /// No text layer and nothing indexable, with why the engine could say.
    Nothing {
        page: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        /// Words the engine returned before the confidence floor was applied, and the best score
        /// among them. `None` when the engine returned no words at all.
        ///
        /// These two numbers are the whole of D21's diagnosis: `words: 0` means the ink was never
        /// segmented (a thresholding or layout problem), while `words: 40, best: 22` means the page
        /// was read and then rejected by the floor (a floor or language problem). The old record
        /// could not distinguish them, so both arrived as "No matches" and neither was actionable.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        words_seen: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        best_confidence: Option<u32>,
    },
}

impl PageOutcome {
    pub fn page(&self) -> u32 {
        match self {
            Self::TextLayer { page } | Self::Recognised { page } | Self::Nothing { page, .. } => {
                *page
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexSummary {
    /// Pages written to the index (text plus recognised).
    pub pages_indexed: u32,
    /// Pages whose extraction failed and were skipped.
    pub pages_skipped: u32,
    /// Why the first skipped page was skipped, as `<code>: <message>`.
    ///
    /// This used to be nothing at all: the loop matched `Err(_) => summary.pages_skipped += 1`, so
    /// every failure except a missing engine was discarded with no record anywhere — not in the
    /// summary, not in the status, not in a log. Windows CI then reported `pages_skipped: 1` for a
    /// legible scanned page and the reason was unrecoverable from the artifact, which is exactly
    /// the "search finds nothing and nothing says why" shape P3.5 exists to end. A skipped page
    /// without its reason is an unseen skip, and unseen skips are banned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped_reason: Option<String>,
    /// Pages indexed from their own text layer.
    pub pages_text: u32,
    /// Pages indexed by on-device recognition because they had no text layer (P3.5).
    pub pages_recognized: u32,
    /// Pages that had no text layer and nothing recognisable on them (P3.5 D-C4).
    ///
    /// Reported rather than dropped: without this count a scanned document indexes "successfully"
    /// with zero rows and nothing anywhere says so.
    pub pages_image_only: u32,
    /// Why the first image-only page had nothing to read, when the engine could say.
    ///
    /// One reason rather than a list: the notice is a single sentence per document, and eight pages
    /// of the same cause is the same fact. `None` means no image-only page, or a cause that was not
    /// recognised, and the notice then says only that there was nothing to read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_only_reason: Option<String>,
    /// One record per page, in page order, saying what happened there.
    ///
    /// Serialised so the status a caller reads back after a remount carries the same detail as the
    /// run that produced it. Bounded by the page count, which the document already imposes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub page_outcomes: Vec<PageOutcome>,

    /// True when a newer request superseded this run before it finished.
    pub cancelled: bool,
}

/// True when `doc_id` has no usable index for `content_hash`.
///
/// The document id is stable across re-imports (P0 dedupes by content hash), so the
/// stored hash — not the row count alone — is what distinguishes "never indexed" from
/// "indexed, then the file changed underneath us". An index that was interrupted never
/// writes the hash, so this returns true again and the work is redone.
pub fn needs_indexing(db: &Db, doc_id: &str, content_hash: Option<&str>) -> Result<bool, AppError> {
    Ok(needs_indexing_detail(db, doc_id, content_hash)?.0)
}

/// [`needs_indexing`] plus the reason for its verdict.
///
/// The trace records the reason, not just the boolean, because "needs_indexing=false" is the
/// single most ambiguous value in this pipeline: it is correct for a fully indexed document and
/// catastrophic for one whose rows exist but whose text does not. The reason distinguishes them,
/// and without it a trace line would only move the guessing one level down.
pub fn needs_indexing_detail(
    db: &Db,
    doc_id: &str,
    content_hash: Option<&str>,
) -> Result<(bool, &'static str), AppError> {
    db.with(|connection| {
        if search::row_count(connection, doc_id)? == 0 {
            return Ok((true, "no_rows"));
        }
        let indexed = app_state::get(connection, &hash_key(doc_id))?;
        if indexed.as_deref() != content_hash {
            return Ok((true, "content_changed"));
        }
        Ok((false, "already_indexed_at_this_hash"))
    })
}

/// Extracts every page of a document into the index, in batches.
///
/// `extract` is called per page and may return an error for a single bad page;
/// `cancelled` is polled between batches; `on_progress` is called after each batch.
///
/// `extract` returns a [`PageText`] rather than a `String` so a page that had a text layer, a page
/// recognition read, and a page with nothing on it stay distinguishable all the way to the summary
/// (P3.5 D-C7). A `String` return would make the first two identical and lose the third entirely.
///
/// Extraction errors are skipped rather than aborting the run — one unreadable page in
/// a 500-page document must not cost the other 499 their index. The exception is
/// [`AppError::PdfiumUnavailable`] and [`AppError::OcrUnavailable`], which cannot be a
/// per-page problem: they abort immediately rather than producing 500 identical failures and a
/// silently empty index. An `OcrLanguageUnavailable` is *not* in that class — it is a property of
/// this document, so the pages are recorded as skipped and the summary carries the reason.
///
/// Blocking: call from a `spawn_blocking` worker.
pub fn run(
    db: &Db,
    doc_id: &str,
    page_count: u32,
    mut extract: impl FnMut(u32) -> Result<PageText, AppError>,
    cancelled: impl Fn() -> bool,
    mut on_progress: impl FnMut(IndexProgress),
) -> Result<IndexSummary, AppError> {
    // Start from a clean slate: rows from a previous generation would otherwise mix
    // with the new ones and return hits for text the file no longer contains.
    db.with(|connection| search::delete_document(connection, doc_id).map(|_| ()))?;

    let mut summary = IndexSummary::default();
    let mut processed = 0u32;

    while processed < page_count {
        if cancelled() {
            summary.cancelled = true;
            return Ok(summary);
        }

        let batch_end = (processed + PAGES_PER_BATCH).min(page_count);
        let mut batch: Vec<(u32, String)> = Vec::with_capacity(PAGES_PER_BATCH as usize);
        // Every page in this batch reported for itself, so the batch-boundary event below would be
        // a duplicate of the last one. Suppressing it keeps "one report per page, plus one per batch
        // for pages that did not report" true instead of double-counting completion.
        let mut reported_every_page = true;

        for page in processed..batch_end {
            match extract(page) {
                Ok(outcome) => {
                    // Per-page progress on the recognition path only. A born-digital page is
                    // milliseconds of extraction and batching is right for it; a recognised page is
                    // seconds, and the bar has to move during it or the run looks dead.
                    let recognised = outcome.used_recognition();
                    absorb_page(outcome, page, &mut batch, &mut summary);
                    if !recognised {
                        reported_every_page = false;
                    } else {
                        on_progress(IndexProgress {
                            doc_id: doc_id.to_string(),
                            done: page + 1,
                            total: page_count,
                        });
                    }
                }
                Err(error) if matches!(error, AppError::PdfiumUnavailable(_)) => {
                    return Err(error);
                }
                // The engine missing is not a property of this page or this document: every page
                // would fail identically, and the honest answer is that this build cannot do the
                // job rather than 500 skipped pages that look like unreadable content.
                Err(error) if matches!(error, AppError::OcrUnavailable(_)) => {
                    return Err(error);
                }
                // The language pack is a property of the bundle, not of this page: `has_language`
                // reads a file, so if `eng.traineddata` is missing every page fails identically.
                // Counting 500 skipped pages would describe a broken install as unreadable
                // documents, and (before D20) it did so with the reason discarded entirely.
                Err(error) if matches!(error, AppError::OcrLanguageUnavailable(_)) => {
                    return Err(error);
                }
                // Every failure is recorded, not counted and dropped. The kind comes from
                // `AppError::code()` so a caller can act on `OCR_FAILED` versus anything else, and
                // the message is the engine's own words — the only thing that can tell a spawn
                // failure from a bad exit status from a timeout.
                Err(error) => {
                    summary.pages_skipped += 1;
                    if summary.skipped_reason.is_none() {
                        summary.skipped_reason = Some(format!("{}: {error}", error.code()));
                    }
                }
            }
        }

        let written = db.with(|connection| search::insert_pages(connection, doc_id, &batch))?;
        summary.pages_indexed += written as u32;
        processed = batch_end;

        if !reported_every_page {
            on_progress(IndexProgress {
                doc_id: doc_id.to_string(),
                done: processed,
                total: page_count,
            });
        }
    }

    Ok(summary)
}

/// Records that a run was deliberately not started, naming why.
///
/// The three early returns in `spawn_indexing` used to write nothing at all, which is the silent
/// shape D20 banned for pages and left in place for documents: no status means the pane's
/// `describeIndexOutcome` receives `null` and renders no line, so an unindexable or vanished
/// document is indistinguishable from a healthy one whose search simply found nothing.
///
/// `done` and `total` are both `total` so the record reads as finished rather than stuck, and the
/// reason travels as `image_only_reason`, the field the pane already prints as the explanatory
/// second sentence. No new field reaches the frontend, so an older UI still shows something.
pub fn mark_skipped(
    db: &Db,
    doc_id: &str,
    total: u32,
    reason: impl Into<String>,
) -> Result<(), AppError> {
    db.with(|connection| {
        write_status(
            connection,
            doc_id,
            &IndexStatus {
                state: IndexState::Done,
                done: total,
                total,
                pages_text: Some(0),
                pages_recognized: 0,
                pages_image_only: 0,
                pages_skipped: 0,
                image_only_reason: Some(reason.into()),
                skipped_reason: None,
                language_unavailable: None,
                page_outcomes: Vec::new(),
            },
        )
    })
}

/// Records the completed index: the hash that was indexed, and a terminal status.
pub fn mark_complete(
    db: &Db,
    doc_id: &str,
    content_hash: Option<&str>,
    total: u32,
    summary: &IndexSummary,
) -> Result<(), AppError> {
    db.with(|connection| {
        if let Some(hash) = content_hash {
            app_state::set(connection, &hash_key(doc_id), hash)?;
        }
        write_status(
            connection,
            doc_id,
            &IndexStatus {
                state: IndexState::Done,
                done: total,
                total,
                // The counts are recorded here, not only returned, because the caller that started
                // the run drops the summary: the UI would otherwise have no way to explain a
                // document whose search returns nothing (D-C7).
                pages_text: Some(summary.pages_text),
                pages_recognized: summary.pages_recognized,
                pages_image_only: summary.pages_image_only,
                pages_skipped: summary.pages_skipped,
                image_only_reason: summary.image_only_reason.clone(),
                skipped_reason: summary.skipped_reason.clone(),
                language_unavailable: None,
                page_outcomes: summary.page_outcomes.clone(),
            },
        )
    })
}

/// Records a terminal failure. The hash is deliberately not written, so the next open
/// retries instead of treating the failed run as authoritative.
pub fn mark_failed(db: &Db, doc_id: &str, total: u32) -> Result<(), AppError> {
    mark_failed_because(db, doc_id, total, None)
}

/// [`mark_failed`] carrying the cause, so the pane can name it.
///
/// The reason is the whole point. `index_document_with_ocr` returns `Err` with a precise sentence
/// ("the bundled text-recognition engine is missing from …"), and before this the caller turned
/// that into a `Failed` status with no reason at all. `describeIndexOutcome` then has nothing to
/// print for a zero-count run and falls back to "No searchable text was found on N pages; the pages
/// may be images without a text layer" — a statement about the *document* that is false when the
/// document is fine and the installation is broken.
///
/// Measured 2026-12-11 against a configured-but-absent engine: the app path knew the cause, the
/// status carried `skipped_reason: None`, and the user would have been told their scan had no text
/// layer. That is the shape of every "it still doesn't work" report on this bug.
pub fn mark_failed_because(
    db: &Db,
    doc_id: &str,
    total: u32,
    reason: Option<String>,
) -> Result<(), AppError> {
    db.with(|connection| {
        write_status(
            connection,
            doc_id,
            &IndexStatus {
                state: IndexState::Failed,
                done: 0,
                total,
                pages_text: Some(0),
                pages_recognized: 0,
                pages_image_only: 0,
                pages_skipped: 0,
                image_only_reason: None,
                skipped_reason: reason,
                language_unavailable: None,
                page_outcomes: Vec::new(),
            },
        )
    })
}

/// Records an in-progress status, so a pane that remounts mid-index can still show it.
pub fn mark_progress(db: &Db, progress: &IndexProgress) -> Result<(), AppError> {
    db.with(|connection| {
        write_status(
            connection,
            &progress.doc_id,
            &IndexStatus {
                state: IndexState::Running,
                done: progress.done,
                total: progress.total,
                pages_text: Some(0),
                pages_recognized: 0,
                pages_image_only: 0,
                pages_skipped: 0,
                image_only_reason: None,
                skipped_reason: None,
                language_unavailable: None,
                page_outcomes: Vec::new(),
            },
        )
    })
}

fn write_status(
    connection: &rusqlite::Connection,
    doc_id: &str,
    status: &IndexStatus,
) -> Result<(), AppError> {
    let json = serde_json::to_string(status).map_err(|e| AppError::Other(e.to_string()))?;
    app_state::set(connection, &status_key(doc_id), &json)
}

/// Reads back a document's index status, if it has one.
pub fn read_status(db: &Db, doc_id: &str) -> Result<Option<IndexStatus>, AppError> {
    db.with(|connection| {
        let raw = app_state::get(connection, &status_key(doc_id))?;
        // A corrupt status is not worth failing a command over; treat it as absent and
        // let the indexer decide from the row count instead.
        Ok(raw.and_then(|json| serde_json::from_str(&json).ok()))
    })
}

/// The state a run needs, re-resolved on every attempt because the file can change
/// underneath a long index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexSource {
    pub content_hash: Option<String>,
    pub page_count: u32,
}

/// Maximum attempts for one document. A file that is rewritten faster than it can be
/// indexed is pathological; giving up after a few tries keeps the worker from spinning
/// forever. The index is left stale (no hash recorded), so an idle re-open retries.
const MAX_ATTEMPTS: u32 = 4;

/// Runs a document's index to completion, surviving re-imports that land mid-run.
///
/// The awkward case this exists for: a user opens a 500-page PDF, then re-opens it (or
/// replaces it) while indexing is still in flight. Only one run may own a document's
/// rows at a time, so the runner in flight cannot be joined by a second — instead it
/// notices it has been superseded, re-resolves the document, and starts again with the
/// new content.
///
/// A restart is triggered only by a **changed content hash**, which is the only thing
/// that makes the work already done worthless. Being interrupted for any other reason
/// (a redundant re-open of the same file) leaves the index incomplete but not wrong, so
/// the run gives up and lets an idle re-open finish it rather than burning CPU on a
/// restart nobody asked for. Recording the hash it *actually* indexed is what keeps
/// this honest: if the file changed again since, the recorded hash will not match and
/// the next open re-indexes.
///
/// `resolve` returns `None` if the document no longer exists, which ends the loop.
///
/// Blocking: call from a `spawn_blocking` worker.
pub fn run_until_current(
    db: &Db,
    service: &IndexService,
    doc_id: &str,
    mut resolve: impl FnMut() -> Result<Option<IndexSource>, AppError>,
    mut extract: impl FnMut(u32) -> Result<PageText, AppError>,
    mut on_progress: impl FnMut(IndexProgress),
) -> Result<IndexSummary, AppError> {
    // Someone else owns this document's rows; they will finish the job.
    //
    // Returning an empty summary here was a silent failure. `IndexSummary::default()` is all zeroes
    // with `cancelled: false`, which every caller reads as "finished, nothing to report", and the
    // pane renders *nothing at all* for all-zero counts. A user who opens a document while another
    // run is still working therefore sees no bar and no notice — indistinguishable from a
    // born-digital document. Measured 2026-12-09: the second run reports all zeroes and writes no
    // status, so `get_index_status` answers `None`. The run it is deferring to is still recorded as
    // `running`, so the pane now has something to show, and this returns `cancelled: true` so a
    // caller cannot mistake it for a completed run.
    let Some(mut ticket) = service.try_begin(doc_id) else {
        return Ok(IndexSummary {
            cancelled: true,
            ..IndexSummary::default()
        });
    };

    let outcome = (|| -> Result<IndexSummary, AppError> {
        // What we last tried to index, set at the top of each attempt. A mismatch with
        // what we resolve now is the only reason to restart.
        let mut attempted: Option<Option<String>>;
        // Kept so that exhausting the attempt cap reports the last attempt's real
        // numbers rather than an empty "nothing happened" summary.
        let mut last = IndexSummary::default();

        for _ in 0..MAX_ATTEMPTS {
            let Some(source) = resolve()? else {
                return Ok(last);
            };
            attempted = Some(source.content_hash.clone());

            let summary = run(
                db,
                doc_id,
                source.page_count,
                &mut extract,
                || !service.is_current(doc_id, ticket),
                &mut on_progress,
            )?;

            if !summary.cancelled {
                mark_complete(
                    db,
                    doc_id,
                    source.content_hash.as_deref(),
                    source.page_count,
                    &summary,
                )?;
                return Ok(summary);
            }
            last = summary;

            // Superseded. A restart is worth it only if the content actually changed:
            // being interrupted while indexing identical bytes leaves valid work behind.
            let changed = match resolve()? {
                Some(current) => attempted.as_ref() != Some(&current.content_hash),
                None => false,
            };
            if !changed {
                return Ok(last);
            }

            ticket = service.renew(doc_id);
        }

        // The attempt cap is reached only by a file that keeps changing underneath us.
        // Report it as cancelled and leave the index stale, so an idle re-open retries.
        Ok(last)
    })();

    // Always released, including on failure, so a later open can try again rather than
    // finding the document permanently claimed by a task that has already died.
    service.finish(doc_id);
    outcome
}

#[derive(Default, Clone, Copy)]
struct DocIndexState {
    generation: u64,
    running: bool,
}

/// Tracks which documents are being indexed and supersedes stale runs.
///
/// One document's indexing is independent of another's, so the generation counter is
/// per document: re-importing file A must not abandon a long index of file B.
pub struct IndexService {
    states: Mutex<HashMap<String, DocIndexState>>,
}

impl std::fmt::Debug for IndexService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let states = self.states.lock().unwrap_or_else(|e| e.into_inner());
        f.debug_struct("IndexService")
            .field("running", &states.values().filter(|s| s.running).count())
            .finish()
    }
}

impl Default for IndexService {
    fn default() -> Self {
        Self::new()
    }
}

impl IndexService {
    pub fn new() -> Self {
        Self {
            states: Mutex::new(HashMap::new()),
        }
    }

    /// Claims the right to index a document, bumping its generation.
    ///
    /// Returns `None` when a run is already in flight for this document. That is
    /// single-writer by design: two runs over the same rows could interleave a delete
    /// with an insert and leave a mixture of two generations of content in the index.
    /// A re-import while indexing is handled by [`invalidate`](Self::invalidate) —
    /// the in-flight run aborts and then re-runs for the new content — not by a second
    /// concurrent run.
    pub fn try_begin(&self, doc_id: &str) -> Option<u64> {
        let mut states = self.states.lock().unwrap_or_else(|e| e.into_inner());
        let state = states.entry(doc_id.to_string()).or_default();
        if state.running {
            return None;
        }
        state.generation += 1;
        state.running = true;
        Some(state.generation)
    }

    /// Whether a run for `doc_id` is already in flight, without claiming the ticket.
    ///
    /// `try_begin` cannot answer the diagnostic question because claiming is a side effect: a
    /// second caller that probed with it would either steal the ticket or be told `None` whether
    /// the document was busy or the probe had already taken it. This peeks, so the trace can say
    /// "someone else is indexing this" without changing what happens.
    pub fn can_begin(&self, doc_id: &str) -> bool {
        let states = self.states.lock().unwrap_or_else(|e| e.into_inner());
        !states.get(doc_id).is_some_and(|state| state.running)
    }

    /// Marks a document's in-flight index as stale, so it stops at its next batch.
    ///
    /// Called when the document is re-imported: the running task cannot be interrupted
    /// mid-extraction, but it polls between batches and will abandon the rest.
    pub fn invalidate(&self, doc_id: &str) {
        let mut states = self.states.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(state) = states.get_mut(doc_id) {
            state.generation += 1;
        }
    }

    /// Takes a fresh ticket for a document whose previous run was superseded.
    ///
    /// The runner calls this between attempts: it already owns the single-writer claim,
    /// so it must not go back through `try_begin` (which would refuse).
    pub fn renew(&self, doc_id: &str) -> u64 {
        let mut states = self.states.lock().unwrap_or_else(|e| e.into_inner());
        let state = states.entry(doc_id.to_string()).or_default();
        state.generation += 1;
        state.running = true;
        state.generation
    }

    /// True while `ticket` is still the newest run for `doc_id`.
    pub fn is_current(&self, doc_id: &str, ticket: u64) -> bool {
        let states = self.states.lock().unwrap_or_else(|e| e.into_inner());
        states.get(doc_id).is_some_and(|s| s.generation == ticket)
    }

    /// Releases the in-flight claim. Safe to call from a task that was superseded.
    pub fn finish(&self, doc_id: &str) {
        let mut states = self.states.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(state) = states.get_mut(doc_id) {
            state.running = false;
        }
    }

    pub fn is_running(&self, doc_id: &str) -> bool {
        let states = self.states.lock().unwrap_or_else(|e| e.into_inner());
        states.get(doc_id).is_some_and(|s| s.running)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Db {
        Db::open_in_memory().unwrap()
    }

    /// Extracts each page's text, recording every page it was asked for.
    fn counting_extract<'a>(
        seen: &'a Mutex<Vec<u32>>,
    ) -> impl Fn(u32) -> Result<PageText, AppError> + 'a {
        move |page| {
            seen.lock().unwrap().push(page);
            Ok(PageText::Text(format!("unique token page{page}")))
        }
    }

    #[test]
    fn recognized_pages_are_counted_separately_from_text_pages() {
        // D-C7. If these two outcomes shared a counter, a scanned document and a born-digital one
        // would report identically, and the UI could not tell the user which one they have.
        let db = db();

        let summary = run(
            &db,
            "doc-1",
            4,
            |page| match page {
                0 | 1 => Ok(PageText::Text(format!("layer text {page}"))),
                _ => Ok(PageText::Recognized(format!("recognized text {page}"))),
            },
            || false,
            |_| {},
        )
        .unwrap();

        assert_eq!(summary.pages_text, 2, "two pages had a text layer");
        assert_eq!(summary.pages_recognized, 2, "two pages were recognized");
        assert_eq!(
            summary.pages_indexed, 4,
            "both kinds are searchable, so both count as indexed"
        );
    }

    #[test]
    fn a_page_with_nothing_on_it_is_reported_and_not_counted_as_indexed() {
        // D-C4: this is the outcome the whole phase exists for. It is a *success*, and it must be
        // visible: the defect being fixed is a scanned document indexing "successfully" with zero
        // rows and nothing anywhere saying why search found nothing.
        let db = db();

        let summary = run(
            &db,
            "doc-1",
            3,
            |_| Ok(PageText::ImageOnly { reason: None }),
            || false,
            |_| {},
        )
        .unwrap();

        assert_eq!(summary.pages_image_only, 3);
        assert_eq!(
            summary.pages_indexed, 0,
            "nothing was written, and that is correct"
        );
        assert_eq!(summary.pages_skipped, 0, "image-only is not a failure");
        assert!(hits(&db, "anything").is_empty());
    }

    #[test]
    fn recognized_text_is_searchable_like_any_other_text() {
        let db = db();

        run(
            &db,
            "doc-1",
            1,
            |_| Ok(PageText::Recognized("harbourmaster".to_string())),
            || false,
            |_| {},
        )
        .unwrap();

        assert_eq!(
            hits(&db, "harbourmaster").len(),
            1,
            "text produced by recognition must reach FTS5 by the same path as the text layer —              otherwise the feature would be indistinguishable from not shipping it"
        );
    }

    #[test]
    fn an_unavailable_engine_aborts_the_run_instead_of_skipping_every_page() {
        // D-C5. A missing engine is not a property of the page or of the document: every page would
        // fail identically, and returning a summary of 500 skipped pages would describe a broken
        // build as unreadable content.
        let db = db();
        let mut asked = 0;

        let result = run(
            &db,
            "doc-1",
            10,
            |_| {
                asked += 1;
                Err(AppError::OcrUnavailable("no engine".to_string()))
            },
            || false,
            |_| {},
        );

        assert!(matches!(result, Err(AppError::OcrUnavailable(_))));
        assert_eq!(
            asked, 1,
            "the run must stop at the first page, not grind through all of them"
        );
    }

    #[test]
    fn a_document_specific_failure_is_counted_and_the_run_continues() {
        // The other half of D-C5: a page that cannot be read is a property of *that page*, so it is
        // skipped and counted rather than aborting the index for the other 499.
        let db = db();

        let summary = run(
            &db,
            "doc-1",
            3,
            |page| {
                if page == 1 {
                    return Err(AppError::OcrFailed("page too large".to_string()));
                }
                Ok(PageText::Text(format!("token page{page}")))
            },
            || false,
            |_| {},
        )
        .unwrap();

        assert_eq!(summary.pages_skipped, 1);
        assert_eq!(summary.pages_indexed, 2);
    }

    #[test]
    fn the_summary_counts_reach_the_stored_status() {
        // The summary is returned to whoever started the run and then dropped — the auto-index path
        // discards it. Without the counts in the stored status, the UI could not explain an empty
        // search result after a pane remount. This is the test that keeps that bridge intact.
        let db = db();

        let summary = run(
            &db,
            "doc-1",
            3,
            |page| match page {
                0 => Ok(PageText::Text("layer".to_string())),
                1 => Ok(PageText::Recognized("read".to_string())),
                _ => Ok(PageText::ImageOnly { reason: None }),
            },
            || false,
            |_| {},
        )
        .unwrap();

        mark_complete(&db, "doc-1", Some("hash-a"), 3, &summary).unwrap();

        let status = read_status(&db, "doc-1")
            .unwrap()
            .expect("a status must be stored");
        assert_eq!(status.state, IndexState::Done);
        assert_eq!(status.pages_recognized, 1);
        assert_eq!(status.pages_image_only, 1);
        assert_eq!(status.pages_skipped, 0);
    }

    #[test]
    fn per_page_outcomes_reach_the_stored_status() {
        // P3.8.5: document totals cannot answer "is this page image-only?". The per-page
        // PageOutcome records already exist in the summary; the stored status (the thing
        // get_index_status returns and index://status emits) must carry them too.
        let db = db();

        let summary = run(
            &db,
            "doc-1",
            3,
            |page| match page {
                0 => Ok(PageText::Text("layer".to_string())),
                1 => Ok(PageText::Recognized("read".to_string())),
                _ => Ok(PageText::ImageOnly {
                    reason: Some(
                        "text recognition read 4 word(s) but none reached the 30% confidence \
                         floor (best 12%)"
                            .to_string(),
                    ),
                }),
            },
            || false,
            |_| {},
        )
        .unwrap();

        mark_complete(&db, "doc-1", Some("hash-a"), 3, &summary).unwrap();

        let status = read_status(&db, "doc-1")
            .unwrap()
            .expect("a status must be stored");
        assert_eq!(status.page_outcomes, summary.page_outcomes);
        assert_eq!(status.page_outcomes.len(), 3, "one outcome per page");
        assert!(matches!(
            status.page_outcomes[0],
            PageOutcome::TextLayer { page: 0 }
        ));
        assert!(matches!(
            status.page_outcomes[1],
            PageOutcome::Recognised { page: 1 }
        ));
        match &status.page_outcomes[2] {
            PageOutcome::Nothing {
                page: 2,
                reason: Some(reason),
                words_seen: Some(4),
                best_confidence: Some(12),
            } => assert!(reason.contains("confidence floor")),
            other => panic!("page 2 must be the image-only outcome: {other:?}"),
        }

        // The wire shape the TypeScript mirror reads: camelCase tags, page numbers unchanged.
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(json["pageOutcomes"][0]["outcome"], "textLayer");
        assert_eq!(json["pageOutcomes"][1]["outcome"], "recognised");
        assert_eq!(json["pageOutcomes"][2]["outcome"], "nothing");
        assert_eq!(json["pageOutcomes"][2]["page"], 2);
    }

    #[test]
    fn a_stored_status_without_page_outcomes_still_reads() {
        // Records written before P3.8.5 have no pageOutcomes field. They must still decode, and
        // a status with no outcomes must not serialize an empty list.
        let old = r#"{"state":"done","done":2,"total":2,"pagesText":2,
                      "pagesRecognized":0,"pagesImageOnly":0,"pagesSkipped":0}"#;
        let status: IndexStatus = serde_json::from_str(old).expect("old status must decode");
        assert!(status.page_outcomes.is_empty());

        let json = serde_json::to_value(&status).unwrap();
        assert!(
            json.get("pageOutcomes").is_none(),
            "an empty outcome list must be omitted, not sent as []: {json}"
        );
    }

    fn hits(db: &Db, query: &str) -> Vec<crate::model::SearchHit> {
        db.with(|connection| search::query(connection, query, 50))
            .unwrap()
    }

    #[test]
    fn indexes_every_page_and_makes_them_searchable() {
        let db = db();
        let seen = Mutex::new(Vec::new());

        let summary = run(&db, "doc-1", 5, counting_extract(&seen), || false, |_| {}).unwrap();

        assert_eq!(summary.pages_indexed, 5);
        assert_eq!(summary.pages_skipped, 0);
        assert!(!summary.cancelled);
        assert_eq!(*seen.lock().unwrap(), vec![0, 1, 2, 3, 4]);

        // Every page is individually findable, with the right page number.
        for page in 0..5u32 {
            let found = hits(&db, &format!("page{page}"));
            assert_eq!(found.len(), 1, "page {page} should be indexed");
            assert_eq!(found[0].page, page);
        }
    }

    #[test]
    fn progress_is_monotonic_and_ends_at_the_page_count() {
        let db = db();
        let seen = Mutex::new(Vec::new());
        let progress = Mutex::new(Vec::new());

        run(
            &db,
            "doc-1",
            100,
            counting_extract(&seen),
            || false,
            |p| progress.lock().unwrap().push(p),
        )
        .unwrap();

        let progress = progress.into_inner().unwrap();
        assert!(!progress.is_empty());

        let mut previous = 0;
        for step in &progress {
            assert_eq!(step.doc_id, "doc-1");
            assert_eq!(step.total, 100);
            assert!(
                step.done > previous,
                "progress must strictly increase: {step:?} after {previous}"
            );
            previous = step.done;
        }
        assert_eq!(progress.last().unwrap().done, 100);

        // Batched, not one event per page: 100 pages at 32/batch is 4 events.
        assert_eq!(progress.len(), 4);
    }

    #[test]
    fn a_shorter_document_than_one_batch_still_reports_completion() {
        let db = db();
        let seen = Mutex::new(Vec::new());
        let progress = Mutex::new(Vec::new());

        let summary = run(
            &db,
            "doc-1",
            3,
            counting_extract(&seen),
            || false,
            |p| progress.lock().unwrap().push(p),
        )
        .unwrap();

        assert_eq!(summary.pages_indexed, 3);
        assert_eq!(progress.into_inner().unwrap().len(), 1);
    }

    #[test]
    fn a_zero_page_document_indexes_nothing_without_reporting_progress() {
        let db = db();
        let progress = Mutex::new(Vec::new());

        let summary = run(
            &db,
            "doc-1",
            0,
            |_| Ok(PageText::ImageOnly { reason: None }),
            || false,
            |p| progress.lock().unwrap().push(p),
        )
        .unwrap();

        assert_eq!(summary.pages_indexed, 0);
        assert!(progress.into_inner().unwrap().is_empty());
    }

    #[test]
    fn re_indexing_replaces_rather_than_duplicating() {
        let db = db();
        let seen = Mutex::new(Vec::new());

        run(&db, "doc-1", 3, counting_extract(&seen), || false, |_| {}).unwrap();
        // Second pass over the same document, as a re-open after a content change.
        run(&db, "doc-1", 3, counting_extract(&seen), || false, |_| {}).unwrap();

        // Row count is unchanged, so the second run replaced the first instead of
        // appending a duplicate generation.
        let count = db
            .with(|connection| search::row_count(connection, "doc-1"))
            .unwrap();
        assert_eq!(count, 3);
        assert_eq!(hits(&db, "page0").len(), 1);
    }

    #[test]
    fn stale_rows_are_gone_after_a_re_index() {
        let db = db();

        run(
            &db,
            "doc-1",
            1,
            |_| Ok(PageText::Text("obsolete wording".to_string())),
            || false,
            |_| {},
        )
        .unwrap();
        assert_eq!(hits(&db, "obsolete").len(), 1);

        run(
            &db,
            "doc-1",
            1,
            |_| Ok(PageText::Text("current wording".to_string())),
            || false,
            |_| {},
        )
        .unwrap();

        assert!(hits(&db, "obsolete").is_empty());
        assert_eq!(hits(&db, "current").len(), 1);
    }

    #[test]
    fn one_bad_page_does_not_cost_the_others_their_index() {
        let db = db();

        let summary = run(
            &db,
            "doc-1",
            4,
            |page| {
                if page == 2 {
                    return Err(AppError::Other("corrupt page".to_string()));
                }
                Ok(PageText::Text(format!("token page{page}")))
            },
            || false,
            |_| {},
        )
        .unwrap();

        assert_eq!(summary.pages_indexed, 3);
        assert_eq!(summary.pages_skipped, 1);
        for page in [0u32, 1, 3] {
            assert_eq!(hits(&db, &format!("page{page}")).len(), 1);
        }
    }

    #[test]
    fn an_unavailable_pdfium_aborts_instead_of_indexing_nothing_silently() {
        let db = db();

        let result = run(
            &db,
            "doc-1",
            4,
            |_| Err(AppError::PdfiumUnavailable("no library".to_string())),
            || false,
            |_| {},
        );

        // A missing library is not a per-page problem: reporting success with an empty
        // index would leave the user with a search that silently never matches.
        let error = result.unwrap_err();
        assert_eq!(error.code(), "PDFIUM_UNAVAILABLE");
    }

    #[test]
    fn cancellation_stops_the_run_before_the_next_batch() {
        let db = db();
        let progress = Mutex::new(Vec::new());
        let seen = Mutex::new(Vec::new());

        // Superseded part-way through: the run must stop instead of finishing all 200.
        let summary = run(
            &db,
            "doc-1",
            200,
            counting_extract(&seen),
            || progress.lock().unwrap().len() >= 2,
            |p| progress.lock().unwrap().push(p),
        )
        .unwrap();

        assert!(summary.cancelled);
        assert_eq!(progress.lock().unwrap().len(), 2);
        assert_eq!(*seen.lock().unwrap(), (0..64).collect::<Vec<u32>>());
        assert_eq!(summary.pages_indexed, 64);
    }

    #[test]
    fn cancellation_before_the_first_batch_does_no_work() {
        let db = db();
        let seen = Mutex::new(Vec::new());

        let summary = run(&db, "doc-1", 50, counting_extract(&seen), || true, |_| {}).unwrap();

        assert!(summary.cancelled);
        assert!(seen.lock().unwrap().is_empty());
        assert_eq!(summary.pages_indexed, 0);
    }

    #[test]
    fn needs_indexing_is_true_when_nothing_is_indexed() {
        let db = db();
        assert!(needs_indexing(&db, "doc-1", Some("hash-a")).unwrap());
    }

    #[test]
    fn needs_indexing_is_false_only_after_a_completed_run_records_the_hash() {
        let db = db();
        let seen = Mutex::new(Vec::new());

        run(&db, "doc-1", 2, counting_extract(&seen), || false, |_| {}).unwrap();
        mark_complete(&db, "doc-1", Some("hash-a"), 2, &IndexSummary::default()).unwrap();

        assert!(!needs_indexing(&db, "doc-1", Some("hash-a")).unwrap());
        // A changed file under the same id must be re-indexed.
        assert!(needs_indexing(&db, "doc-1", Some("hash-b")).unwrap());
    }

    #[test]
    fn an_interrupted_run_leaves_the_index_stale_so_it_is_redone() {
        let db = db();
        let events = Mutex::new(0u32);

        // Cancelled, so no hash is recorded even though some rows exist.
        run(
            &db,
            "doc-1",
            100,
            |page| Ok(PageText::Text(format!("text {page}"))),
            || *events.lock().unwrap() >= 1,
            |_| *events.lock().unwrap() += 1,
        )
        .unwrap();

        assert!(needs_indexing(&db, "doc-1", Some("hash-a")).unwrap());
    }

    #[test]
    fn a_failed_run_is_not_treated_as_indexed() {
        let db = db();
        mark_failed(&db, "doc-1", 10).unwrap();
        assert!(needs_indexing(&db, "doc-1", Some("hash-a")).unwrap());

        let status = read_status(&db, "doc-1").unwrap().unwrap();
        assert_eq!(status.state, IndexState::Failed);
        assert_eq!(status.total, 10);
    }

    #[test]
    fn a_failed_run_keeps_the_cause_it_was_given() {
        // The status is the only thing the pane reads, so a reason dropped here is a reason the
        // user never sees. Before `mark_failed_because` existed the cause was discarded at this
        // exact point and a missing engine rendered as "your pages may be images".
        let db = db();
        mark_failed_because(
            &db,
            "doc-1",
            3,
            Some("the bundled engine is missing from C:/ocr/tesseract.exe".to_string()),
        )
        .unwrap();

        let status = read_status(&db, "doc-1").unwrap().unwrap();
        assert_eq!(status.state, IndexState::Failed);
        assert_eq!(
            status.skipped_reason.as_deref(),
            Some("the bundled engine is missing from C:/ocr/tesseract.exe"),
            "the cause must survive into the status the pane prints"
        );
    }

    #[test]
    fn status_round_trips_through_app_state() {
        let db = db();
        mark_progress(
            &db,
            &IndexProgress {
                doc_id: "doc-1".to_string(),
                done: 32,
                total: 100,
            },
        )
        .unwrap();

        let status = read_status(&db, "doc-1").unwrap().unwrap();
        assert_eq!(status.state, IndexState::Running);
        assert_eq!(status.done, 32);
        assert_eq!(status.total, 100);

        mark_complete(&db, "doc-1", Some("h"), 100, &IndexSummary::default()).unwrap();
        assert_eq!(
            read_status(&db, "doc-1").unwrap().unwrap().state,
            IndexState::Done
        );
    }

    #[test]
    fn a_corrupt_status_is_absent_rather_than_an_error() {
        let db = db();
        db.with(|connection| app_state::set(connection, &status_key("doc-1"), "not json"))
            .unwrap();

        assert_eq!(read_status(&db, "doc-1").unwrap(), None);
    }

    #[test]
    fn status_of_an_unknown_document_is_none() {
        let db = db();
        assert_eq!(read_status(&db, "never-seen").unwrap(), None);
    }

    #[test]
    fn status_keys_are_per_document() {
        let db = db();

        mark_complete(&db, "doc-1", Some("h"), 5, &IndexSummary::default()).unwrap();
        mark_failed(&db, "doc-2", 9).unwrap();

        assert_eq!(
            read_status(&db, "doc-1").unwrap().unwrap().state,
            IndexState::Done
        );
        assert_eq!(
            read_status(&db, "doc-2").unwrap().unwrap().state,
            IndexState::Failed
        );
    }

    #[test]
    fn index_service_hands_out_one_ticket_per_document() {
        let service = IndexService::new();

        let first = service.try_begin("doc-1").unwrap();
        assert!(service.is_current("doc-1", first));
        assert!(service.is_running("doc-1"));

        // A second concurrent index of the same document is refused: two runs over the
        // same rows could interleave a delete with an insert.
        assert_eq!(service.try_begin("doc-1"), None);

        // A different document is unaffected.
        let other = service.try_begin("doc-2").unwrap();
        assert!(service.is_current("doc-2", other));

        service.finish("doc-1");
        assert!(!service.is_running("doc-1"));
        assert!(service.is_running("doc-2"));
    }

    #[test]
    fn a_new_run_supersedes_the_previous_ticket() {
        let service = IndexService::new();

        let stale = service.try_begin("doc-1").unwrap();
        service.finish("doc-1");
        let fresh = service.try_begin("doc-1").unwrap();

        assert!(service.is_current("doc-1", fresh));
        assert!(
            !service.is_current("doc-1", stale),
            "the superseded run must not consider itself current"
        );
    }

    #[test]
    fn invalidate_stops_an_in_flight_run_without_freeing_the_single_writer_claim() {
        let service = IndexService::new();
        let ticket = service.try_begin("doc-1").unwrap();

        service.invalidate("doc-1");

        // The running task sees itself as superseded...
        assert!(!service.is_current("doc-1", ticket));
        // ...but the claim is still held, so nothing else can start writing these rows
        // while the old run is winding down.
        assert!(service.is_running("doc-1"));
        assert_eq!(service.try_begin("doc-1"), None);

        service.finish("doc-1");
        // Generation 1 was the first claim, invalidate bumped it to 2, so the next
        // claim is 3 — what matters is that indexing can start again at all.
        assert_eq!(service.try_begin("doc-1"), Some(3));
    }

    #[test]
    fn renew_gives_the_winding_down_runner_a_fresh_ticket() {
        let service = IndexService::new();
        let first = service.try_begin("doc-1").unwrap();
        service.invalidate("doc-1");

        let second = service.renew("doc-1");

        assert!(service.is_current("doc-1", second));
        assert!(!service.is_current("doc-1", first));
        assert_ne!(first, second);
        assert!(service.is_running("doc-1"));
    }

    #[test]
    fn invalidating_an_untracked_document_is_harmless() {
        let service = IndexService::new();
        service.invalidate("never-started");
        // Nothing is claimed, so the next open can index normally.
        assert!(service.try_begin("never-started").is_some());
    }

    fn source(hash: &str, pages: u32) -> IndexSource {
        IndexSource {
            content_hash: Some(hash.to_string()),
            page_count: pages,
        }
    }

    /// A short scan must report progress **per page**, not per batch.
    ///
    /// `PAGES_PER_BATCH` is 32, so an 8-page scan used to emit exactly one event — at the very end —
    /// and the bar never appeared at all. Measured 2026-12-09 against the reported D20: the user saw
    /// no progress indicator at any point on an 8-page document, because there was nothing to see
    /// until after the last page had already been recognised. Recognition is seconds per page, so
    /// batching it is the difference between a moving bar and a run that looks dead.
    ///
    /// The second half of the assertion is that this does **not** change born-digital behaviour: a
    /// text-layer page is milliseconds and must still be reported once per batch.
    #[test]
    fn a_short_scan_reports_progress_per_page() {
        use std::sync::{Arc, Mutex};

        let db = db();
        let progress = Arc::new(Mutex::new(Vec::new()));
        let summary = run(
            &db,
            "doc-scan",
            8,
            |_| Ok(PageText::Recognized("word".to_string())),
            || false,
            |p| progress.lock().unwrap().push(p),
        )
        .unwrap();
        assert_eq!(summary.pages_recognized, 8);
        let seen: Vec<(u32, u32)> = progress
            .lock()
            .unwrap()
            .iter()
            .map(|p| (p.done, p.total))
            .collect();
        assert_eq!(
            seen,
            vec![
                (1, 8),
                (2, 8),
                (3, 8),
                (4, 8),
                (5, 8),
                (6, 8),
                (7, 8),
                (8, 8)
            ],
            "an 8-page recognition run must report each page as it completes; one event at the \
             end leaves the bar invisible for the whole run"
        );

        let progress = Arc::new(Mutex::new(Vec::new()));
        run(
            &db,
            "doc-born-digital",
            8,
            |_| Ok(PageText::Text("layer".to_string())),
            || false,
            |p| progress.lock().unwrap().push(p),
        )
        .unwrap();
        assert_eq!(
            progress.lock().unwrap().len(),
            1,
            "a text-layer document is still reported once per batch; per-page events for it would \
             be pure noise"
        );
    }

    /// D20, ruled 2026-12-09: outcome is decided per page, and a failing page keeps its reason.
    ///
    /// The user's contract is mixed — some pages English, some German — and the requirement is that
    /// the English pages stay searchable regardless of what their neighbours did. The pipeline is
    /// already per-page (`extract` is called once per page), so this row pins the two properties that
    /// make that promise real and that nothing else asserts:
    ///
    /// * a page that fails is recorded with its reason, and does not stop the page after it;
    /// * the summary never reports a skip whose cause is unknown.
    #[test]
    fn a_failing_page_is_recorded_with_its_reason_and_does_not_stop_the_next() {
        let db = db();
        let service = IndexService::new();

        let summary = run_until_current(
            &db,
            &service,
            "doc-1",
            || Ok(Some(source("hash-mixed", 3))),
            |page| {
                if page == 1 {
                    return Err(AppError::OcrFailed(
                        "engine exited 1: bad_alloc".to_string(),
                    ));
                }
                Ok(PageText::Recognized(format!("token page{page}")))
            },
            |_| {},
        )
        .unwrap();

        assert_eq!(
            summary.pages_recognized, 2,
            "the pages either side of the failure must still be indexed: {summary:?}"
        );
        assert_eq!(summary.pages_skipped, 1, "{summary:?}");
        assert_eq!(
            summary.skipped_reason.as_deref(),
            Some("OCR_FAILED: text recognition failed: engine exited 1: bad_alloc"),
            "a skipped page whose reason is discarded is an unseen skip; D20's whole defect was \
             that Windows CI reported `pages_skipped: 1` and nothing could say why. Got {summary:?}"
        );
    }

    /// A run that defers to one already in flight must not report a silent success.
    ///
    /// `IndexSummary::default()` is all zeroes with `cancelled: false`, which reads as "finished,
    /// nothing to report". The pane renders *nothing at all* for all-zero counts, so a second run
    /// over a document another task is already indexing left the user with no bar and no notice —
    /// measured 2026-12-09 against the reported D20, where the deferred run reported all zeroes and
    /// wrote no status at all. `cancelled: true` is the honest shape: this run did not do the work.
    #[test]
    fn a_run_that_defers_to_one_in_flight_does_not_claim_success() {
        let db = db();
        let service = IndexService::new();
        let owner = service.try_begin("doc-1").expect("first claim");

        let summary = run_until_current(
            &db,
            &service,
            "doc-1",
            || Ok(Some(source("hash-a", 3))),
            |page| Ok(PageText::Text(format!("token page{page}"))),
            |_| {},
        )
        .unwrap();

        assert!(
            summary.cancelled,
            "a deferred run must not report itself as completed: {summary:?}"
        );
        assert_eq!(
            summary.pages_text
                + summary.pages_recognized
                + summary.pages_image_only
                + summary.pages_skipped,
            0,
            "the deferred run indexed nothing, and must say so rather than reporting page counts"
        );
        assert!(!service.is_running("doc-1") || service.is_current("doc-1", owner));
    }

    #[test]
    fn run_until_current_indexes_and_records_the_hash_it_used() {
        let db = db();
        let service = IndexService::new();

        let summary = run_until_current(
            &db,
            &service,
            "doc-1",
            || Ok(Some(source("hash-a", 3))),
            |page| Ok(PageText::Text(format!("token page{page}"))),
            |_| {},
        )
        .unwrap();

        assert_eq!(summary.pages_indexed, 3);
        assert!(!service.is_running("doc-1"));
        assert!(!needs_indexing(&db, "doc-1", Some("hash-a")).unwrap());
        assert_eq!(hits(&db, "page2").len(), 1);
    }

    #[test]
    fn a_reimport_mid_run_restarts_the_index_for_the_new_content() {
        let db = db();
        let service = IndexService::new();
        // The document resolves to 40 pages (straddling two batches) on the first
        // attempt, then to a *different file* (new hash, 5 pages) afterwards.
        let attempts = Mutex::new(0u32);

        let summary = run_until_current(
            &db,
            &service,
            "doc-1",
            || {
                let mut attempts = attempts.lock().unwrap();
                *attempts += 1;
                if *attempts == 1 {
                    Ok(Some(source("hash-old", 40)))
                } else {
                    Ok(Some(source("hash-new", 5)))
                }
            },
            |page| Ok(PageText::Text(format!("token page{page}"))),
            |_| {
                // Land the re-import during the first batch: a later generation for the
                // same document, so the run in flight sees itself superseded.
                service.invalidate("doc-1");
            },
        )
        .unwrap();

        assert!(!summary.cancelled);
        // The second attempt indexed the *new* content and recorded its hash.
        assert_eq!(summary.pages_indexed, 5);
        assert!(!needs_indexing(&db, "doc-1", Some("hash-new")).unwrap());
        assert!(needs_indexing(&db, "doc-1", Some("hash-old")).unwrap());
        assert!(service.try_begin("doc-1").is_some());
        service.finish("doc-1");
    }

    #[test]
    fn repeated_invalidation_without_a_content_change_does_not_restart_the_work() {
        let db = db();
        let service = IndexService::new();
        let extracts = Mutex::new(0u32);

        let summary = run_until_current(
            &db,
            &service,
            "doc-1",
            || Ok(Some(source("unchanged", 100))),
            |page| {
                *extracts.lock().unwrap() += 1;
                Ok(PageText::Text(format!("token page{page}")))
            },
            // Superseded after every batch, but the file never actually changes: a
            // redundant re-open. Restarting would redo work that is still valid.
            |_| service.invalidate("doc-1"),
        )
        .unwrap();

        assert!(summary.cancelled);
        // Exactly one batch: the run gives up rather than restarting identical work.
        assert_eq!(*extracts.lock().unwrap(), PAGES_PER_BATCH);
        // Left stale, so an idle reopen finishes it.
        assert!(needs_indexing(&db, "doc-1", Some("unchanged")).unwrap());
        assert!(!service.is_running("doc-1"));
    }

    #[test]
    fn a_document_that_really_changes_on_every_attempt_stops_instead_of_spinning() {
        let db = db();
        let service = IndexService::new();
        let extracts = Mutex::new(0u32);
        let resolves = Mutex::new(0u32);

        // A *different* hash every time it is asked, so each restart is genuinely
        // justified and the attempt cap is the only thing that ends the loop.
        let summary = run_until_current(
            &db,
            &service,
            "doc-1",
            || {
                let mut resolves = resolves.lock().unwrap();
                *resolves += 1;
                Ok(Some(source(&format!("hash-{resolves}"), 100)))
            },
            |page| {
                *extracts.lock().unwrap() += 1;
                Ok(PageText::Text(format!("token page{page}")))
            },
            |_| service.invalidate("doc-1"),
        )
        .unwrap();

        // Bounded work: MAX_ATTEMPTS x one batch, never an unbounded retry loop.
        assert!(summary.cancelled);
        assert_eq!(*extracts.lock().unwrap(), MAX_ATTEMPTS * PAGES_PER_BATCH);
        assert!(!service.is_running("doc-1"));
    }

    #[test]
    fn a_vanished_document_ends_the_run_without_error() {
        let db = db();
        let service = IndexService::new();

        let summary = run_until_current(
            &db,
            &service,
            "doc-1",
            || Ok(None),
            |_| Ok(PageText::Text("unused".to_string())),
            |_| {},
        )
        .unwrap();

        assert_eq!(summary.pages_indexed, 0);
        assert!(!service.is_running("doc-1"));
    }

    #[test]
    fn a_second_runner_defers_to_the_one_in_flight() {
        let db = db();
        let service = IndexService::new();
        let _owner = service.try_begin("doc-1").unwrap();
        let extracts = Mutex::new(0u32);

        let summary = run_until_current(
            &db,
            &service,
            "doc-1",
            || Ok(Some(source("hash-a", 10))),
            |page| {
                *extracts.lock().unwrap() += 1;
                Ok(PageText::Text(format!("token page{page}")))
            },
            |_| {},
        )
        .unwrap();

        // It did no work at all, and crucially did not release the owner's claim.
        assert_eq!(summary.pages_indexed, 0);
        assert_eq!(*extracts.lock().unwrap(), 0);
        assert!(service.is_running("doc-1"));
    }

    #[test]
    fn a_failed_run_releases_the_claim_so_a_later_open_can_retry() {
        let db = db();
        let service = IndexService::new();

        let result = run_until_current(
            &db,
            &service,
            "doc-1",
            || Ok(Some(source("hash-a", 2))),
            |_| Err(AppError::PdfiumUnavailable("no library".to_string())),
            |_| {},
        );

        assert!(result.is_err());
        // The claim must not outlive the task, or the document could never be indexed.
        assert!(!service.is_running("doc-1"));
        assert!(service.try_begin("doc-1").is_some());
    }

    #[test]
    fn one_documents_reimport_does_not_supersede_anothers_index() {
        let service = IndexService::new();

        let long_run = service.try_begin("doc-big").unwrap();
        // Re-importing a different file must not abandon the long index.
        let other = service.try_begin("doc-small").unwrap();
        service.finish("doc-small");

        assert!(service.is_current("doc-big", long_run));
        assert!(service.is_current("doc-small", other));
    }

    #[test]
    fn finishing_an_unknown_document_is_harmless() {
        let service = IndexService::new();
        service.finish("never-started");
        assert!(!service.is_running("never-started"));
    }

    #[test]
    fn a_stored_layer_path_follows_the_content_hash_and_the_file() {
        let db = db();
        let dir = std::env::temp_dir().join(format!("docreader-p384-ptr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let layer = dir.join("scan (searchable 1).pdf");
        std::fs::write(&layer, b"%PDF-1.4\n").unwrap();
        let path = layer.to_string_lossy().to_string();

        record_layer_path(&db, "doc-1", Some("hash-a"), &path).unwrap();
        assert_eq!(
            stored_layer_path(&db, "doc-1", Some("hash-a")).unwrap(),
            Some(path.clone()),
            "a pointer recorded for this content resolves to its file"
        );
        assert_eq!(
            stored_layer_path(&db, "doc-1", Some("hash-b")).unwrap(),
            None,
            "a changed document must not keep serving a layer built from the old bytes"
        );
        assert_eq!(stored_layer_path(&db, "doc-1", None).unwrap(), None);

        std::fs::remove_file(&layer).unwrap();
        assert_eq!(
            stored_layer_path(&db, "doc-1", Some("hash-a")).unwrap(),
            None,
            "a pointer whose file is gone must not be returned"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
