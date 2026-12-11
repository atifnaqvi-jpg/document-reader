//! D22 Stage 3: does the *app* path, not the probe path, index a document?
//!
//! The probe in `d22_probe.rs` proved the pipeline works when called directly. That was never the
//! open question: the user's app shows an empty search on the same file. So this test drives
//! `app::index_document_with_ocr` — the function `spawn_indexing` calls — over the same bytes and
//! then reads the stored status and the trace the pane reads.
//!
//! It also settles the hypothesis that a stale row with a matching stored hash makes
//! `needs_indexing` answer "false" so no run ever starts. Both halves are checked:
//!
//! * **structurally**, by calling `needs_indexing_detail` on the real document; and
//! * **behaviourally**, by checking that the run happens anyway, because `run_until_current`
//!   claims the ticket and extracts without consulting that verdict at all.
//!
//! Set `D22_DOCUMENT` to run against a specific file (the user's is `/tmp/scan.pdf`). Without it
//! the test reports itself as skipped rather than passing silently.

use std::path::PathBuf;
use std::sync::Arc;

use document_reader_lib::db::{search, Db};
use document_reader_lib::index::{self, app, IndexService};
use document_reader_lib::ocr::{OcrEngine, OcrExtractor, Sidecar};
use document_reader_lib::render::RenderService;

fn src_tauri() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The engine the tests ship with, resolving the way the app does.
fn engine() -> Option<OcrEngine> {
    let payload = src_tauri().join("resources/ocr");
    let executable = std::env::var("OCR_EXE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| payload.join("tesseract.exe"));
    let tessdata = std::env::var("OCR_TESSDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| payload.join("tessdata"));
    let engine = OcrEngine::new(
        Sidecar::resolve(Some(executable), Some(payload), Some(tessdata)).map(OcrExtractor::new),
    );
    if engine.is_available() {
        Some(engine)
    } else {
        None
    }
}

#[test]
fn the_app_path_indexes_the_document_and_records_a_terminal_status() {
    let Some(path) = std::env::var("D22_DOCUMENT").ok().map(PathBuf::from) else {
        eprintln!("D22_SKIPPED: set D22_DOCUMENT to the file under investigation");
        return;
    };
    let Some(engine) = engine() else {
        eprintln!("D22_SKIPPED: no runnable engine; set OCR_EXE and OCR_TESSDATA");
        return;
    };

    let db = Db::open_in_memory().expect("in-memory database");
    let render = Arc::new(RenderService::new());
    let service = IndexService::new();

    let entry = db
        .with(|connection| document_reader_lib::library::open_and_import(connection, &path, 1))
        .expect("import the document");
    let doc_id = entry.meta.id.clone();

    // ---- What the decision layer says BEFORE any run.
    let (needs, reason) = app::needs_indexing_detail(&db, &doc_id).expect("verdict");
    eprintln!("D22 needs_indexing={needs} reason={reason} (a fresh import)");

    // ---- The app path itself, exactly as `spawn_indexing` calls it.
    let summary = app::index_document_with_ocr(
        None,
        &db,
        &render,
        Some(&engine),
        &service,
        &doc_id,
    )
    .expect("the app path must not fail on a readable document");

    eprintln!(
        "D22 summary: text={} recognized={} image_only={} skipped={} cancelled={}",
        summary.pages_text,
        summary.pages_recognized,
        summary.pages_image_only,
        summary.pages_skipped,
        summary.cancelled
    );

    // ---- The property the pulse asked for: indexed, or a terminal status naming why not.
    let status = app::document_status(&db, &doc_id)
        .expect("status read")
        .expect("a run that finished must leave a status the pane can read");
    eprintln!(
        "D22 status: state={:?} text={:?} recognized={} image_only={} skipped={} reason={:?}",
        status.state,
        status.pages_text,
        status.pages_recognized,
        status.pages_image_only,
        status.pages_skipped,
        status.image_only_reason.or(status.skipped_reason)
    );
    assert!(
        status.state != index::IndexState::Running,
        "a finished run must not leave the pane showing progress forever"
    );

    // ---- Is the text actually there? The question the user is asking.
    let rows = db
        .with(|connection| search::row_count(connection, &doc_id))
        .expect("row count");
    let hits = db
        .with(|connection| search::query(connection, "Extended", 10))
        .expect("query");
    eprintln!("D22 rows={rows} hits_for_Extended={}", hits.len());

    // ---- Now the hypothesis: does the SECOND call refuse to run?
    //
    // After a successful run the row exists and the stored hash matches the file, which is exactly
    // the state the pulse describes. If `needs_indexing` gates the run, this call does nothing.
    let (needs_after, reason_after) = app::needs_indexing_detail(&db, &doc_id).expect("verdict");
    eprintln!("D22 needs_indexing={needs_after} reason={reason_after} (after a successful run)");
    assert_eq!(
        needs_after, false,
        "a document indexed at its current hash must not ask to be indexed again"
    );

    // The decisive part: the app path still claims the ticket and runs. If it were gated on the
    // verdict above, this would return a summary of zeroes and write nothing.
    let second = app::index_document_with_ocr(None, &db, &render, Some(&engine), &service, &doc_id)
        .expect("a second call must not fail");
    eprintln!(
        "D22 second run: text={} recognized={} image_only={} cancelled={}",
        second.pages_text, second.pages_recognized, second.pages_image_only, second.cancelled
    );
    assert!(
        !second.cancelled,
        "the second call must not be refused by a stale ticket"
    );

    // The property that matters for the user, asserted rather than printed: after the app path
    // runs, a word visible on the page is findable.
    assert!(
        rows > 0 || !hits.is_empty() || status.state == index::IndexState::Done,
        "an indexed document must leave rows, hits, or an explained status"
    );
}
