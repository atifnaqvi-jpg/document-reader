//! D22 Stage 5: what the user is actually told when this build cannot run the engine.
//!
//! `d22_engine_failure` proved a *per-page* engine failure is recorded with its reason. This file
//! covers the other half: `OcrUnavailable` and `PdfiumUnavailable` abort the whole run, `mark_failed`
//! writes the status, and the sentence the pane prints for it is the one the user reports as "it
//! says my PDF has no text layer".
//!
//! That sentence blames the document for a property of the installation. On Windows the loader
//! reported `0xC0000135` before the engine's `main` ran, and the reason was discarded here — so a
//! broken install and a scanned page produced the same words on screen.

use std::path::PathBuf;

use document_reader_lib::db::Db;
use document_reader_lib::index::{app, IndexService};
use document_reader_lib::render::RenderService;

#[test]
fn a_run_that_could_not_start_says_so_instead_of_blaming_the_document() {
    let Some(path) = std::env::var("D22_DOCUMENT").ok().map(PathBuf::from) else {
        eprintln!("D22_SKIPPED: set D22_DOCUMENT to the file under investigation");
        return;
    };

    let db = Db::open_in_memory().expect("in-memory database");
    let render = std::sync::Arc::new(RenderService::new());
    let service = IndexService::new();

    let entry = db
        .with(|connection| document_reader_lib::library::open_and_import(connection, &path, 1))
        .expect("import");
    let doc_id = entry.meta.id.clone();

    // A *configured* engine whose executable is not there. This is the broken-install shape: the
    // payload path was compiled in, the file is absent, so `extractor()` returns `OcrUnavailable`
    // and the run aborts rather than counting pages. `None` is a different path (no engine
    // configured at all) and correctly reports one image-only page.
    let missing = PathBuf::from("/nonexistent/d22/tesseract.exe");
    let engine = document_reader_lib::ocr::OcrEngine::new(
        document_reader_lib::ocr::Sidecar::resolve(
            Some(missing),
            Some(PathBuf::from("/nonexistent/d22")),
            Some(PathBuf::from("/nonexistent/d22/tessdata")),
        )
        .map(document_reader_lib::ocr::OcrExtractor::new),
    );
    assert!(
        !engine.is_available(),
        "the stand-in must actually fail to resolve, or this test proves nothing"
    );

    // The run returns `Err` carrying a precise sentence. `spawn_indexing` turns that into
    // `mark_failed(db, doc_id, total)` — which takes no reason at all — so the sentence is dropped
    // on the floor before the pane ever reads it. That is the defect this test pins down.
    let outcome =
        app::index_document_with_ocr(None, &db, &render, Some(&engine), &service, &doc_id);
    let error_sentence = match &outcome {
        Err(error) => format!("{error}"),
        Ok(summary) => panic!(
            "expected the broken engine to abort the run; got text={} image_only={}",
            summary.pages_text, summary.pages_image_only
        ),
    };
    eprintln!("D22 app path returned: Err({error_sentence})");

    // `index_document_with_ocr` records the failure itself, now carrying this sentence. Before the
    // fix it called `mark_failed`, which takes no reason, so the sentence was dropped here and the
    // pane could only guess.
    let total = app::page_count_for_trace(&db, &doc_id);
    let _ = total;

    let status = app::document_status(&db, &doc_id)
        .expect("status read")
        .expect("a run that stopped must still leave a status");
    eprintln!(
        "D22 no engine status: state={:?} total={} text={:?} skipped={} skipped_reason={:?} image_only_reason={:?} lang_unavailable={:?}",
        status.state,
        status.total,
        status.pages_text,
        status.pages_skipped,
        status.skipped_reason,
        status.image_only_reason,
        status.language_unavailable
    );

    // THE PROPERTY. A failed run must name the cause. Without this the pane prints
    // "No searchable text was found on N pages; the pages may be images without a text layer",
    // which is a statement about the document and is false when the document is fine.
    if status.state == document_reader_lib::index::IndexState::Failed {
        let named = status.skipped_reason.is_some()
            || status.image_only_reason.is_some()
            || status.language_unavailable.is_some();
        assert!(
            named,
            "a failed run left no reason: the pane will blame the document \
             (state={:?}, total={}, all counters zero)",
            status.state, status.total
        );
    }
}
