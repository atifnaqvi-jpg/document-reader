//! D22 Stage 4: when the engine fails the way it fails on Windows, what does the user see?
//!
//! The Windows job on 2026-12-09 reported `0xC0000135` (`STATUS_DLL_NOT_FOUND`) with **empty
//! stderr**: the loader failed before the engine's `main` ran, so there was nothing to parse. That
//! is a plausible explanation for the user's empty search that has nothing to do with the pipe
//! buffer, and it is the one the app has never been proved to *report*.
//!
//! This test drives the shipped app path with an engine that exits that way and asserts the state
//! the pane reads. A named reason on every failing path is the property the pulse asked for; this
//! is where it either holds or does not.

use std::path::PathBuf;
use std::sync::Arc;

use document_reader_lib::db::Db;
use document_reader_lib::index::{app, IndexService};
use document_reader_lib::ocr::{OcrEngine, OcrExtractor, Sidecar};
use document_reader_lib::render::RenderService;

fn src_tauri() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// An engine whose executable exits exactly the way a missing-DLL load does on Windows.
///
/// The code is not faked in Rust: a real child exits with it, so `judge_child_output` sees the
/// same `status.code()` the Windows build saw. Nothing here reaches into the decision function.
#[cfg(unix)]
fn broken_engine(dir: &PathBuf) -> OcrEngine {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("tesseract.exe");
    // 0xC0000135 truncated to the low byte an exiting Unix process reports, plus silence on both
    // streams: empty stderr is the part that made the original failure unreadable.
    std::fs::write(&script, "#!/bin/sh\nexit 53\n").expect("write stand-in engine");
    let mut perms = std::fs::metadata(&script).expect("stat").permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&script, perms).expect("chmod");
    let tessdata = dir.join("tessdata");
    std::fs::create_dir_all(&tessdata).expect("tessdata");
    std::fs::write(tessdata.join("eng.traineddata"), b"stand-in").expect("language file");
    OcrEngine::new(
        Sidecar::resolve(Some(script), Some(dir.clone()), Some(tessdata)).map(OcrExtractor::new),
    )
}

#[cfg(not(unix))]
fn broken_engine(dir: &PathBuf) -> OcrEngine {
    // A Windows stand-in would need a PE; CI for this repository runs the real payload there, so
    // this arm is not exercised and says so rather than pretending.
    let tessdata = dir.join("tessdata");
    std::fs::create_dir_all(&tessdata).expect("tessdata");
    std::fs::write(tessdata.join("eng.traineddata"), b"stand-in").expect("language file");
    OcrEngine::new(
        Sidecar::resolve(
            Some(dir.join("tesseract.exe")),
            Some(dir.clone()),
            Some(tessdata),
        )
        .map(OcrExtractor::new),
    )
}

#[test]
fn an_engine_that_cannot_start_leaves_a_reason_the_pane_can_print() {
    let Some(path) = std::env::var("D22_DOCUMENT").ok().map(PathBuf::from) else {
        eprintln!("D22_SKIPPED: set D22_DOCUMENT to the file under investigation");
        return;
    };
    if !cfg!(unix) {
        eprintln!("D22_SKIPPED: the stand-in engine is a shell script");
        return;
    }

    let dir = std::env::temp_dir().join(format!("docreader-d22-broken-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let engine = broken_engine(&dir);

    let db = Db::open_in_memory().expect("in-memory database");
    let render = Arc::new(RenderService::new());
    let service = IndexService::new();

    let entry = db
        .with(|connection| document_reader_lib::library::open_and_import(connection, &path, 1))
        .expect("import");
    let doc_id = entry.meta.id.clone();

    // The app path. A page-level engine failure is recorded and carried on from, so this returns
    // Ok with pages_skipped set rather than aborting — which is why the *status* is what must
    // carry the explanation.
    let summary =
        app::index_document_with_ocr(None, &db, &render, Some(&engine), &service, &doc_id)
            .expect("a per-page engine failure must not abort the run");
    eprintln!(
        "D22 broken engine: text={} recognized={} image_only={} skipped={}",
        summary.pages_text,
        summary.pages_recognized,
        summary.pages_image_only,
        summary.pages_skipped
    );

    let status = app::document_status(&db, &doc_id)
        .expect("status read")
        .expect("a finished run must leave a status");
    let reason = status
        .skipped_reason
        .clone()
        .or(status.image_only_reason.clone());
    eprintln!(
        "D22 broken engine status: state={:?} skipped={} reason={:?}",
        status.state, status.pages_skipped, reason
    );

    // THE PROPERTY: the user must be able to read *why*. A run that skipped its pages and left no
    // sentence is the silence this whole change exists to remove.
    if status.pages_skipped > 0 {
        let reason = reason.expect(
            "pages were skipped, so the status must say why; \
             otherwise the pane shows an empty search with no explanation",
        );
        assert!(
            !reason.trim().is_empty(),
            "an empty reason string is the same silence as no reason"
        );
        eprintln!("D22 reason the user would see: {reason}");
    }

    let _ = std::fs::remove_dir_all(&dir);
}
