//! D27: the panic itself, reproduced on a real managed app.
//!
//! The other D27 test reads `lib.rs` as text and asserts the two sides agree. That is a guard, not
//! a measurement: it would still pass if `state()` had stopped panicking, and it says nothing about
//! what the operator actually hit. This one builds a Tauri app with `mock_builder` — a real
//! `Manager` with a real state map — and calls the same lookup `spawn_indexing` called.
//!
//! The reported symptom was "no index-trace.log was generated at all", with a pane that rendered
//! the path correctly. `state::<T>()` is what made that possible: it panics on a type that was never
//! managed, and on a detached blocking worker that panic is swallowed by the runtime, so the task
//! died before its first `record()` and nothing anywhere said why.

use std::sync::Arc;

use document_reader_lib::ocr::OcrEngine;

/// `spawn_indexing` asked for `Arc<OcrEngine>` while the app managed the bare `OcrEngine`.
///
/// This is the reproduction: the lookup panics, and the panic happens *before* any work, which is
/// exactly why there was no trace line rather than a wrong one.
#[test]
fn asking_for_the_arc_when_the_bare_type_was_managed_panics() {
    use tauri::Manager;

    let app = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("mock app builds");

    // The pre-fix registration: the bare type.
    app.manage(OcrEngine::new(Err(
        document_reader_lib::model::AppError::FileNotFound("no engine in this test".into()),
    )));

    // The pre-fix lookup. `state()` panics rather than returning None; that is the whole defect.
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = app.state::<Arc<OcrEngine>>();
    }));
    assert!(
        caught.is_err(),
        "state::<Arc<OcrEngine>>() must panic when only OcrEngine was managed -- that panic, \
         swallowed on a detached worker, is why no trace file was ever written (D27)"
    );
}

/// The fixed shape: register the `Arc`, look up the `Arc`.
///
/// Both halves matter. Registering the `Arc` alone would still leave `state()` panicking if a
/// caller kept asking for the bare type, so this asserts the pair the code now uses.
#[test]
fn asking_for_the_arc_when_the_arc_was_managed_resolves() {
    use tauri::Manager;

    let app = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("mock app builds");

    app.manage(Arc::new(OcrEngine::new(Err(
        document_reader_lib::model::AppError::FileNotFound("no engine in this test".into()),
    ))));

    let looked_up = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        app.try_state::<Arc<OcrEngine>>().is_some()
    }));
    assert!(
        looked_up.expect("the fixed registration and lookup must not panic"),
        "the fixed registration and lookup must agree"
    );
}

/// `try_state` is the reason a future mismatch becomes a message instead of a lost task.
///
/// With nothing managed it returns `None` rather than panicking, which is what lets the workers
/// name the missing type in the trace and in the index status.
#[test]
fn try_state_reports_a_missing_type_instead_of_panicking() {
    use tauri::Manager;

    let app = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("mock app builds");

    let looked_up = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        app.try_state::<Arc<OcrEngine>>().is_none()
    }));
    assert!(
        looked_up.expect("try_state must not panic on a miss"),
        "a miss must be reported, not raised"
    );

    // And the guarded body turns that into a sentence, which is what the trace records.
    let gap = document_reader_lib::index::trace::guard(
        || -> Result<(), document_reader_lib::index::trace::StateGap> {
            if app.try_state::<Arc<OcrEngine>>().is_none() {
                panic!("managed state missing: Arc<OcrEngine>");
            }
            Ok(())
        },
    )
    .expect_err("the guarded body must report the missing state");
    assert!(gap.to_string().contains("Arc<OcrEngine>"), "{gap}");
}
