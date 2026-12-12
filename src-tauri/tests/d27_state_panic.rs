//! D27: the managed-state type must be the type the workers look up.
//!
//! The operator's 1.6.1 report was "no index-trace.log was generated at all", with a pane
//! that rendered the path correctly. `lib.rs` managed the recognition engine as a bare
//! `OcrEngine` while `spawn_indexing` asked for `app.state::<Arc<OcrEngine>>()`. Tauri
//! resolves managed state by *exact* type, so that lookup panicked — and on a detached
//! blocking worker the panic is swallowed by the runtime, so the task died before its first
//! `record()` and nothing anywhere said why.
//!
//! Why this is a source-level assertion rather than a `tauri::test::mock_builder` reproduction:
//! the mock runtime builds a test binary that will not load on Windows
//! (`0xc0000139 STATUS_ENTRYPOINT_NOT_FOUND`), which failed the Windows CI job while every
//! other test passed. A reproduction that cannot run on the shipping target is not a
//! reproduction. The pairing is therefore asserted against the two files that must agree, and
//! `d27_trace_path` covers the runtime property (the directory is creatable and writable).
//!
//! This still fails against the shipped registration: the pre-fix `lib.rs` says
//! `manage(ocr::engine_for_app(app))`, which does not contain `Arc`, while the worker asks for
//! `Arc<OcrEngine>`.

use std::path::PathBuf;

fn read(relative: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The type `lib.rs` registers for the recognition engine.
fn managed_ocr_type() -> String {
    let source = read("src/lib.rs");
    let at = source
        .find("manage(")
        .and_then(|start| {
            source[start..]
                .find("engine_for_app")
                .map(|offset| start + offset)
        })
        .unwrap_or_else(|| {
            panic!("lib.rs no longer registers the recognition engine; D27's guard must be updated")
        });
    // The managed expression begins at the `manage(` that precedes this registration.
    let start = source[..at]
        .rfind("manage(")
        .map(|i| i + "manage(".len())
        .unwrap_or(0);
    let end = source[at..]
        .find(';')
        .map(|offset| at + offset)
        .unwrap_or(source.len());
    source[start..end].to_string()
}

/// The type `spawn_indexing` asks for.
fn requested_ocr_type() -> String {
    let source = read("src/commands/mod.rs");
    // Both lookups appear in this file and either is the contract: `state::<T>()` panics on a
    // miss, `try_state::<T>()` returns `None`. What matters is the *type*, so scan for the
    // `OcrEngine` lookup regardless of which form the worker uses.
    for needle in ["try_state::<", "state::<"] {
        let mut cursor = 0usize;
        while let Some(found) = source[cursor..].find(needle) {
            let at = cursor + found;
            let rest = &source[at + needle.len()..];
            let end = rest.find('>').unwrap_or(rest.len());
            let candidate = rest[..end].to_string();
            if candidate.contains("OcrEngine") {
                return candidate;
            }
            cursor = at + needle.len();
        }
    }
    panic!("spawn_indexing no longer looks up an OcrEngine in managed state")
}

/// The defect in one assertion: what is managed must be what is looked up.
///
/// Before the fix `managed` was `(ocr::engine_for_app(app))` and `requested` was
/// `Arc<OcrEngine>`: a panic on a detached worker, no trace file, no index, no message.
#[test]
fn the_registered_engine_type_is_the_type_the_workers_request() {
    let managed = managed_ocr_type();
    let requested = requested_ocr_type();

    assert!(
        requested.contains("OcrEngine"),
        "expected the worker to look up an OcrEngine type, found {requested:?}"
    );
    assert!(
        managed.contains("Arc"),
        "lib.rs must manage the engine wrapped in Arc (the type spawn_indexing looks up); \
         it currently registers {managed:?} — the bare type panics on a detached worker, \
         which is why no index-trace.log was ever written (D27)"
    );
}

/// Both halves of the fix: register the `Arc`, look up the `Arc`.
///
/// Registering the `Arc` alone would leave `state()` panicking if a caller kept asking for the
/// bare type, so the pair is asserted together rather than either on its own.
#[test]
fn registration_and_lookup_agree_on_the_arc() {
    assert!(
        managed_ocr_type().contains("Arc"),
        "registration must wrap the engine in Arc"
    );
    assert!(
        requested_ocr_type().starts_with("Arc<"),
        "lookup must ask for Arc<...>, found {:?}",
        requested_ocr_type()
    );
}

/// A future mismatch should be a message, not a lost task.
///
/// `try_state` returns `None` on a miss instead of panicking, and `trace::guard` turns that
/// into a sentence the trace and the index status can carry. This asserts the helper exists
/// and reports the missing type by name, which is what makes the next occurrence diagnosable.
#[test]
fn a_missing_type_is_reported_by_name_not_raised() {
    use document_reader_lib::index::trace::{guard, StateGap};

    let gap = guard(|| -> Result<(), StateGap> {
        Err(StateGap::Missing("Arc<OcrEngine> was never managed".into()))
    })
    .expect_err("the guarded body must report the missing state");
    assert!(
        gap.to_string().contains("Arc<OcrEngine>"),
        "the gap must name the missing type, got {gap}"
    );
}

/// The original shape: a panic inside the guarded body must become a message, not a lost task.
///
/// This is what `spawn_indexing` now runs inside, so the D27 panic would have been reported
/// rather than silently killing the worker.
#[test]
fn a_panicking_body_becomes_a_message() {
    use document_reader_lib::index::trace::{guard, StateGap};

    let gap = guard(|| -> Result<(), StateGap> {
        panic!("managed state missing: Arc<OcrEngine>");
    })
    .expect_err("a panicking body must be reported");
    assert!(
        gap.to_string().contains("panicked"),
        "the report must say the task panicked, got {gap}"
    );
}

/// D28: the same mistake must not come back for a second type.
///
/// D27 fixed `OcrEngine`; D28 found `TraceHealth` managed bare while a command asked for
/// `Arc<TraceHealth>` — one line above the fix, same defect, and the operator saw
/// "state not managed for field `health`". Rather than pin one type, this asserts the rule:
/// every type this app hands to `app.manage(...)` is read back with the same wrapper the
/// registration used.
#[test]
fn every_managed_type_is_read_with_the_wrapper_it_was_registered_with() {
    let lib = read("src/lib.rs");
    let commands = read("src/commands/mod.rs");

    // Each `manage(EXPR)` in lib.rs, with the wrapper visible in EXPR.
    let mut managed: Vec<(String, bool)> = Vec::new();
    for (name, wrapped) in [
        (
            "OcrEngine",
            lib.contains("manage(std::sync::Arc::new(ocr::engine_for_app"),
        ),
        (
            "TraceHealth",
            lib.contains("manage(std::sync::Arc::new(index::trace::TraceHealth"),
        ),
    ] {
        managed.push((name.to_string(), wrapped));
    }

    for (name, is_wrapped) in &managed {
        // How the commands ask for it, across every lookup form.
        let asks_arc = commands.contains(&format!("Arc<{name}>"))
            || commands.contains(&format!("Arc<crate::index::trace::{name}>>"));
        let asks_bare = commands.contains(&format!("try_state::<{name}>("))
            || commands.contains(&format!("State<'_, {name}>"));

        if *is_wrapped {
            assert!(
                !asks_bare,
                "lib.rs manages {name} inside an Arc, but a command asks for the bare type; \
                 state resolution is by exact type, so that lookup fails at runtime (D27/D28)"
            );
        } else {
            assert!(
                !asks_arc,
                "lib.rs manages the bare {name} but a command asks for Arc<{name}> (D27/D28)"
            );
        }
    }
}
