//! D27: where does `index-trace.log` actually go, and can that directory be created?
//!
//! The operator's report on 1.6.1 was "no index-trace.log was generated at all", and the pane
//! named `C:\Users\Atif\AppData\Roaming\com.docupro.app\index-trace.log`. That path was *displayed*
//! by `get_index_trace_path`, so the question this test settles is not "what does the constant
//! say" — it is whether the directory that command names is one the app can create and write.
//!
//! Resolution mirrors `app.path().app_data_dir()` exactly (tauri 2.12, `src/path/desktop.rs`):
//!
//! ```text
//! dirs::data_dir().join(<bundle identifier>)
//! ```
//!
//! so this drives the same `dirs` call and the same identifier the app ships with, rather than
//! re-deriving the path from a string and hoping it matches. On Linux `data_dir()` is
//! `$XDG_DATA_HOME`; on Windows it is `FOLDERID_RoamingAppData`, i.e. `%APPDATA%`.

use std::path::{Path, PathBuf};

/// The identifier in `tauri.conf.json`, read from the file rather than duplicated here.
///
/// A copied literal would keep passing after the config changed, which is the one failure this
/// test exists to prevent: the pane names a directory derived from the identifier.
fn bundle_identifier() -> String {
    let config = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tauri.conf.json");
    let text = std::fs::read_to_string(&config)
        .unwrap_or_else(|e| panic!("read {}: {e}", config.display()));
    let key = "\"identifier\"";
    let at = text
        .find(key)
        .unwrap_or_else(|| panic!("no {key} in {}", config.display()));
    let rest = &text[at + key.len()..];
    let colon = rest.find(':').expect("identifier is a key");
    let rest = &rest[colon + 1..];
    let open = rest.find('"').expect("identifier is a string");
    let rest = &rest[open + 1..];
    let close = rest.find('"').expect("identifier is a terminated string");
    rest[..close].to_string()
}

/// `app_data_dir()` as tauri computes it: `dirs::data_dir().join(identifier)`.
fn app_data_dir_like_tauri() -> PathBuf {
    dirs::data_dir()
        .expect("the platform must have a data directory")
        .join(bundle_identifier())
}

#[test]
fn the_identifier_is_the_one_the_pane_names() {
    assert_eq!(bundle_identifier(), "com.docupro.app");
}

/// The pane tells the user to look at `<app data dir>/index-trace.log`. This asserts the file it
/// names is the file the writer writes — one path, not two that agree by inspection.
#[test]
fn the_path_shown_to_the_user_is_the_path_that_is_written() {
    let dir = app_data_dir_like_tauri();
    let shown = document_reader_lib::index::trace::trace_path(&dir);
    assert_eq!(shown, dir.join("index-trace.log"));
    assert_eq!(
        shown.file_name().and_then(|n| n.to_str()),
        Some(document_reader_lib::index::trace::TRACE_FILE),
        "the displayed name and the written name must be the same constant"
    );
}

/// The directory must be creatable, because `try_append` calls `create_dir_all` on it and a user
/// whose AppData lacks the folder would otherwise get a silent no-trace.
///
/// This runs against a scratch directory rather than the real AppData: a test must not write into
/// the developer's profile. The property under test is that resolving-then-creating-then-appending
/// is a chain that works, which is what the shipping app does on every open.
#[test]
fn the_resolved_directory_can_be_created_and_written() {
    let scratch = std::env::temp_dir().join(format!(
        "d27-appdata-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::remove_dir_all(&scratch);

    // The scratch dir stands in for the identifier directory and does not exist yet, which is the
    // first-run shape on a clean install.
    let data_dir = scratch.join(bundle_identifier());
    assert!(
        !data_dir.exists(),
        "the test must start from an absent directory"
    );

    let written =
        document_reader_lib::index::trace::try_append(&data_dir, "ts=1 doc=d outcome=done")
            .expect("the trace directory must be creatable");
    assert!(written.is_file(), "{} must exist", written.display());

    let text = std::fs::read_to_string(&written).unwrap();
    assert_eq!(text, "ts=1 doc=d outcome=done\n");

    let _ = std::fs::remove_dir_all(&scratch);
}

/// The real directory is reported, not asserted on: on a machine where AppData is restricted the
/// app must still say where it *would* write, which is what the pane shows.
#[test]
fn the_real_app_data_directory_is_resolvable_on_this_platform() {
    let dir = app_data_dir_like_tauri();
    let shown = document_reader_lib::index::trace::trace_path(&dir);
    println!("D27 trace path on this platform: {}", shown.display());
    assert!(shown.is_absolute(), "{} must be absolute", shown.display());
    assert!(
        shown.ends_with(Path::new("com.docupro.app").join("index-trace.log")),
        "{} must sit under the bundle identifier",
        shown.display()
    );
}

/// D27's root cause: managed state is looked up by its **exact type**.
///
/// `lib.rs` managed the bare `OcrEngine` while `spawn_indexing` asked for `Arc<OcrEngine>`, so
/// `state()` panicked on every open — before the first trace line, which is why no file ever
/// existed and why search found nothing. Nothing caught it because a panic on a detached blocking
/// worker is swallowed, and no test asserted the two sides agree.
///
/// This asserts the shape the fix relies on: the app registers `Arc<OcrEngine>`, and the workers
/// ask for the same. It reads `lib.rs` as text because the registration is a call inside a setup
/// closure; a change that removes the `Arc` there fails here rather than on the operator's machine.
#[test]
fn the_engine_is_managed_as_the_arc_type_the_workers_ask_for() {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let lib = std::fs::read_to_string(src.join("lib.rs")).expect("read lib.rs");
    assert!(
        lib.contains("app.manage(std::sync::Arc::new(ocr::engine_for_app(app)))"),
        "lib.rs must manage Arc<OcrEngine>; a bare OcrEngine makes every indexing worker panic \
         in state() before it can write a trace (D27)"
    );

    let commands = std::fs::read_to_string(src.join("commands/mod.rs")).expect("read commands");
    assert!(
        commands.contains("app.try_state::<Arc<OcrEngine>>()"),
        "the indexing workers must look the engine up as Arc<OcrEngine>"
    );
    assert!(
        !commands.contains("app.state::<Arc<OcrEngine>>()"),
        "`state()` panics on a type that was never managed, and that panic is swallowed on a \
         detached worker; use `try_state` so a miss becomes a message"
    );
}
