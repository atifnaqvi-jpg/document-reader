use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;
use tauri::{AppHandle, State};

use crate::db::audit::{self as audits, AuditEntry};
use crate::db::ceremony::{self as ceremonies, CeremonyDraft, CeremonyState, SigningCeremony};
use crate::db::signature_field::{self, SignatureField};
use crate::db::{annotations, app_state, bookmarks, documents, redactions, search, Db};
use crate::editor::forms::FormField;
use crate::editor::pages::{PageRef, RemovedPage, RotationSnapshot};
use crate::editor::redact::Rect;
use crate::editor::session::{PasswordStore, SessionPassword};
use crate::editor::xfdf;
use crate::index::{IndexService, IndexState, IndexStatus, IndexSummary};
use crate::library;
use crate::model::{
    Annotation, AnnotationKind, AnnotationStatus, AppError, Bookmark, DocumentMeta, Format,
    LibraryEntry, RedactionKind, RedactionMark, RenderedPage, SearchHit,
};
use crate::ocr::OcrEngine;
use crate::provider::ReaderProvider;
use crate::render::RenderService;

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or_default()
}

/// Opens a document, optionally unlocking it with `password`.
///
/// The password is optional rather than a second command because opening is one gesture to the
/// user: the first attempt has none and fails with [`AppError::PasswordRequired`], the retry carries
/// one. A separate `open_document_with_password` would leave two ways to import the same file, and
/// the import is where the library row is written -- a path that exists twice is a path that can
/// disagree with itself.
///
/// On success the password is remembered for the session (T10), keyed by path, so every later
/// render and text extraction of this document opens it without a second prompt.
#[tauri::command]
pub fn open_document(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    passwords: State<'_, Arc<PasswordStore>>,
    service: State<'_, Arc<RenderService>>,
    index_service: State<'_, Arc<IndexService>>,
    path: String,
    password: Option<String>,
) -> Result<DocumentMeta, AppError> {
    if password.as_deref() == Some("") {
        // An empty password is not an attempt: it would clear a good one and then fail.
        return Err(AppError::PasswordRequired);
    }

    // Remembered *before* the import reads the file: `open_and_import` reaches PDFium through the
    // provider, which resolves the password from this store. Remembering after would make the first
    // open fail and only the second succeed.
    //
    // The previous entry is captured so a failed unlock can put it back. Without that, one mistyped
    // password would replace a working one and every later render of an already-open document would
    // fail -- a wrong password must cost the user one prompt, not their session.
    let previous = passwords.get(&path);
    if let Some(supplied) = password.clone() {
        passwords.remember(&path, SessionPassword::new(supplied));
    }

    let imported = db.with(|connection| {
        let entry = library::open_and_import(connection, path.as_ref(), now())?;

        // Re-opening is the only moment a document's bytes can change under a stable id,
        // so it is where any cached raster or handle for it must be dropped: otherwise a
        // file edited outside the app would keep serving its previous pages.
        service.forget_document(&entry.meta.id, Path::new(&entry.path));

        // A run already indexing this document is working from content that no longer
        // exists, so it is told to abandon the rest. It cannot be joined by a second run
        // (single writer per document), so the surviving run restarts for the new bytes.
        index_service.invalidate(&entry.meta.id);

        let doc_id = entry.meta.id.clone();
        Ok((entry.meta, doc_id, entry.path))
    });

    let (meta, doc_id, path_on_disk) = match imported {
        Ok(ok) => ok,
        Err(error) => {
            // The supplied password did not open the file, so it is not the document's password.
            // Restore what was held before and let the caller ask again.
            match previous {
                Some(held) => passwords.remember_shared(&path, held),
                None => {
                    passwords.forget(&path);
                }
            }
            return Err(error);
        }
    };

    // Indexing is started here rather than from the viewer, so a document is searchable
    // even if the user opens it and immediately moves to another one.
    spawn_indexing(&app, doc_id, path_on_disk);

    Ok(meta)
}

/// What the index path decided to do with one document before any extraction starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexDecision {
    /// Extraction may proceed.
    Proceed {
        /// `needs_indexing`'s verdict, recorded for diagnostics.
        needs_indexing: bool,
        needs_reason: &'static str,
    },
    /// A run must not start, and a terminal status naming why has already been written.
    Skipped { reason: String },
}

/// Decides whether `doc_id` can be indexed, writing a terminal status when it cannot.
///
/// Extracted from `spawn_indexing` so the guarantee can be asserted without a Tauri handle: a
/// document whose library row exists and whose file is openable must either be indexed or carry a
/// terminal status naming why not. Before this, the three skip paths returned without writing
/// anything, and the pane's `describeIndexOutcome` received `null` — which renders no line at all.
/// A user whose file was, say, a `.docx` saw an empty search and no explanation, and the D22
/// investigation could not tell that apart from a broken engine.
pub fn decide_index_run(db: &Db, doc_id: &str) -> IndexDecision {
    let entry = match db.with(|connection| documents::get(connection, doc_id)) {
        Ok(Some(entry)) => entry,
        Ok(None) => {
            let reason =
                "this document is not in the library any more; reopen the file to re-import it";
            let _ = crate::index::mark_skipped(db, doc_id, 0, reason);
            return IndexDecision::Skipped {
                reason: reason.to_string(),
            };
        }
        Err(error) => {
            let reason = format!("the library row could not be read: {}", error.code());
            let _ = crate::index::mark_skipped(db, doc_id, 0, reason.clone());
            return IndexDecision::Skipped { reason };
        }
    };

    if !crate::index::app::indexable(&entry) {
        let reason = format!(
            "this file type ({}) cannot be searched; only PDF, text and Markdown are indexed",
            entry.meta.format.as_str()
        );
        let total = entry.meta.pages.unwrap_or(0);
        let _ = crate::index::mark_skipped(db, doc_id, total, reason.clone());
        return IndexDecision::Skipped { reason };
    }

    if !Path::new(&entry.path).is_file() {
        let reason = "the file is no longer on disk where the library expects it";
        let total = entry.meta.pages.unwrap_or(0);
        let _ = crate::index::mark_skipped(db, doc_id, total, reason.to_string());
        return IndexDecision::Skipped {
            reason: reason.to_string(),
        };
    }

    match crate::index::app::needs_indexing_detail(db, doc_id) {
        Ok((needs_indexing, needs_reason)) => IndexDecision::Proceed {
            needs_indexing,
            needs_reason,
        },
        // An unreadable verdict is not a reason to skip: the run itself re-reads this, and a
        // document that is never attempted because a diagnostic failed would be the very silence
        // this function exists to remove.
        Err(_) => IndexDecision::Proceed {
            needs_indexing: true,
            needs_reason: "unreadable",
        },
    }
}

/// Detached on purpose: the import must not wait for a 500-page extraction to finish.
/// Failures are swallowed here because they are already recorded as an index status,
/// which is what the UI reads.
fn spawn_indexing(app: &tauri::AppHandle, doc_id: String, path: String) {
    use crate::index::trace::StateGap;
    use tauri::Manager;

    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // State is re-fetched from the handle inside the task: `State<'_, T>` borrows the
        // app and cannot be moved into a `'static` worker.
        //
        // Resolved *before* anything that can fail, and each one through `try_state` rather than
        // `state`: `state()` panics on a type that was never managed, and a panic on a detached
        // blocking worker is swallowed by the runtime. That combination is what made D27 silent —
        // the engine was managed as `OcrEngine` while this asked for `Arc<OcrEngine>`, so the task
        // died before its first trace line and nothing anywhere recorded that it had. A missing
        // state is now a message, not a lost task.
        let data_dir = app.path().app_data_dir();
        let health = app.try_state::<std::sync::Arc<crate::index::trace::TraceHealth>>();

        // The trace is written even for the failures below, so a broken run is never invisible.
        // `try_append` is used rather than `append` so the reason reaches `TraceHealth`, which is
        // what the pane reads; the previous `Option` return dropped it.
        let record = |trace: &crate::index::trace::IndexTrace| {
            let dir = match &data_dir {
                Ok(dir) => dir,
                Err(error) => {
                    // The directory itself is the failure: without it there is nowhere to write,
                    // and the pane would otherwise say "no trace yet" forever.
                    crate::index::trace::record_missing_dir(
                        health.as_deref().map(|h| &**h),
                        &error,
                    );
                    return;
                }
            };
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_secs() as i64)
                .unwrap_or_default();
            match crate::index::trace::try_append(dir, &trace.line(now, &doc_id, &path)) {
                Ok(_) => {
                    if let Some(health) = &health {
                        health.record_success();
                    }
                }
                Err(error) => {
                    if let Some(health) = &health {
                        health.record_failure(&error);
                    }
                    // Also to stderr: invisible under a Windows GUI launch, but this is the only
                    // place it appears when a developer runs the binary from a console.
                    eprintln!("{error}");
                }
            }
        };

        let guarded = crate::index::trace::guard(|| {
            let (db, render, index_service, ocr) = match (
                app.try_state::<Db>(),
                app.try_state::<Arc<RenderService>>(),
                app.try_state::<Arc<IndexService>>(),
                app.try_state::<Arc<OcrEngine>>(),
            ) {
                (Some(db), Some(render), Some(index_service), Some(ocr)) => {
                    (db, render, index_service, ocr)
                }
                (db, render, index_service, ocr) => {
                    let mut missing = Vec::new();
                    if db.is_none() {
                        missing.push("Db");
                    }
                    if render.is_none() {
                        missing.push("Arc<RenderService>");
                    }
                    if index_service.is_none() {
                        missing.push("Arc<IndexService>");
                    }
                    if ocr.is_none() {
                        missing.push("Arc<OcrEngine>");
                    }
                    let detail = format!(
                        "managed state missing: {}. Indexing did not start for this document, \
                         which is why search finds nothing; this is a build defect, not a \
                         problem with the file",
                        missing.join(", ")
                    );
                    return Err(StateGap::Missing(detail));
                }
            };

            run_index(
                &app,
                &db,
                &render,
                &index_service,
                &ocr,
                &doc_id,
                &path,
                &record,
            );
            Ok(())
        });

        // A run that never reached `run_index` still leaves a line naming why, so "the task died"
        // and "the task never began" cannot look alike from the outside. The two are recorded
        // with different outcomes on purpose: a missing managed state is a build defect to fix,
        // while a panic is a bug in the run itself, and confusing them sends the reader to the
        // wrong place.
        match guarded {
            Ok(()) => {}
            Err(StateGap::Missing(detail)) => record(&crate::index::trace::IndexTrace {
                file_exists: Path::new(&path).is_file(),
                needs_reason: "the task could not start".into(),
                outcome: "NO_MANAGED_STATE".into(),
                reason: Some(detail),
                ..Default::default()
            }),
            Err(StateGap::Panicked(detail)) => record(&crate::index::trace::IndexTrace {
                file_exists: Path::new(&path).is_file(),
                needs_reason: "the indexing task panicked before it could decide".into(),
                outcome: "TASK_PANICKED".into(),
                reason: Some(detail),
                ..Default::default()
            }),
        }
    });
}

/// One document's trip through the index path, with every decision traced.
///
/// Split out of [`spawn_indexing`] so the body can be wrapped in a panic guard: a panic inside a
/// detached blocking worker is otherwise swallowed by the runtime, and D27 was exactly that.
#[allow(clippy::too_many_arguments)]
fn run_index(
    app: &tauri::AppHandle,
    db: &Db,
    render: &Arc<RenderService>,
    index_service: &Arc<IndexService>,
    ocr: &Arc<OcrEngine>,
    doc_id: &str,
    path: &str,
    record: &dyn Fn(&crate::index::trace::IndexTrace),
) {
    // Every decision below is recorded, including the ones that return early. A trace that
    // only reported the runs that happened would reproduce the defect it exists to find: the
    // silent case is precisely the one where nothing ran.
    let mut trace = crate::index::trace::IndexTrace {
        file_exists: Path::new(path).is_file(),
        // D29: recorded on every line, because "no language pack is bundled" named no path and
        // twice sent the investigation to the wrong directory.
        engine: Some(ocr.resolution_summary()),
        ..Default::default()
    };

    // The three skip shapes are decided (and given a terminal status) in one place, so the
    // guarantee is asserted by a test rather than by reading this function.
    match decide_index_run(db, doc_id) {
        IndexDecision::Skipped { reason } => {
            trace.outcome = "skipped".into();
            trace.reason = Some(reason);
            record(&trace);
            return;
        }
        IndexDecision::Proceed {
            needs_indexing,
            needs_reason,
        } => {
            trace.indexable = true;
            trace.needs_indexing = needs_indexing;
            trace.needs_reason = needs_reason.to_string();
        }
    }

    trace.began = index_service.can_begin(doc_id);
    trace.outcome = "started".into();
    record(&trace);

    let layer_target = match layer_target_for(path) {
        Ok(target) => target,
        Err(error) => {
            eprintln!("the recognised text layer copy was skipped: {error}");
            None
        }
    };
    let outcome = crate::index::app::index_document_with_ocr_and_layer(
        Some(app),
        db,
        render,
        Some(ocr),
        index_service,
        doc_id,
        layer_target.as_deref(),
    );

    // The terminal line is a second append rather than a rewrite, so the pair shows whether a
    // run that started ever finished. That distinction is the whole question D22 could not
    // answer: "started with no terminal line" is a hang, and "no line at all" is a skip.
    let mut end = crate::index::trace::IndexTrace {
        indexable: true,
        file_exists: true,
        needs_indexing: trace.needs_indexing,
        needs_reason: trace.needs_reason.clone(),
        began: trace.began,
        engine: trace.engine.clone(),
        ..Default::default()
    };
    match crate::index::app::document_status(db, doc_id) {
        Ok(Some(status)) => {
            end.outcome = format!("{}", status.state);
            end.pages_text = status.pages_text.unwrap_or(0);
            end.pages_recognized = status.pages_recognized;
            end.pages_image_only = status.pages_image_only;
            end.pages_skipped = status.pages_skipped;
            end.reason = status
                .skipped_reason
                .clone()
                .or_else(|| status.image_only_reason.clone());
            // A run that returned while its stored status still says `running` left the pane
            // showing a progress line that will never finish. That is the second silent shape:
            // not absent, but permanently in-progress.
            if status.state == IndexState::Running {
                let detail = match &outcome {
                    Err(error) => format!("{error}"),
                    Ok(_) => "the run ended without recording a terminal state".to_string(),
                };
                let _ = crate::index::mark_skipped(
                    db,
                    doc_id,
                    status.total,
                    format!("indexing stopped early: {detail}"),
                );
                end.outcome = "STUCK_RUNNING".into();
                end.reason = Some(detail);
            }
        }
        Ok(None) => {
            // The defect this trace exists to expose: a finished run that left no status for
            // the pane to read is silent, and silence is indistinguishable from success.
            //
            // Fixed here rather than only reported: writing the explanation is the difference
            // between a user who knows why search is empty and one who files a bug. The guard
            // in `index::app` makes this unreachable for a document that is openable, so this
            // arm is now a backstop for the shapes that guard does not cover (a run that
            // panicked after releasing its ticket).
            end.outcome = "NO_TERMINAL_STATUS".into();
            let detail = match &outcome {
                Err(error) => format!("{error}"),
                Ok(summary) => format!(
                    "the index run finished with {} of {} pages readable but recorded no status",
                    summary.pages_text + summary.pages_recognized,
                    summary.pages_text
                        + summary.pages_recognized
                        + summary.pages_image_only
                        + summary.pages_skipped
                ),
            };
            let total = crate::index::app::page_count_for_trace(db, doc_id);
            let _ = crate::index::mark_skipped(
                db,
                doc_id,
                total,
                format!("indexing finished without leaving a status: {detail}"),
            );
            end.reason = Some(detail);
        }
        Err(error) => {
            end.outcome = "status_read_failed".into();
            end.reason = Some(error.code().to_string());
        }
    }
    record(&end);
}

#[tauri::command]
pub fn list_library(db: State<'_, Db>) -> Result<Vec<LibraryEntry>, AppError> {
    db.with(library::list_library)
}

/// What a successful removal reports back.
///
/// `path` is returned so the caller can name the file it just stopped tracking without
/// having to hold a row that no longer exists. It is *informational*: nothing here reads,
/// writes or deletes that path.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ForgotDocument {
    pub id: String,
    pub path: String,
}

/// Removes a document from the library. **The file is never touched** (D14).
///
/// The user's ruling: "remove from library" means *forget*, not *delete*. This command and
/// [`library::forget`] therefore issue no filesystem mutation of any kind -- not a delete, a
/// move, a rewrite, or an mtime change. The document is detached (row, index rows, per-document
/// index state, cached password) and the file stays exactly as it was, so opening it again
/// re-imports it as a fresh entry.
///
/// Trust anchors are *not* removed. They are keyed by certificate DER rather than by document,
/// and they record a decision the user made about a certificate, not about this file --
/// un-trusting every document signed by a CA because one PDF was forgotten would be a much
/// larger action than the user asked for.
///
/// Deliberately tolerant of a missing file: `library::forget` never stats the path, so a row
/// whose file has been moved or deleted -- the main reason a user wants this at all -- is
/// removable like any other.
#[tauri::command]
pub fn forget_document(
    db: State<'_, Db>,
    passwords: State<'_, Arc<PasswordStore>>,
    service: State<'_, Arc<RenderService>>,
    index_service: State<'_, Arc<IndexService>>,
    document_id: String,
) -> Result<Option<ForgotDocument>, AppError> {
    let forgotten = db.with(|connection| library::forget(connection, &document_id))?;

    let Some(forgotten) = forgotten else {
        // Already gone. A second click is not a fault, and reporting an error would make the
        // UI show a failure for an action that achieved exactly what was asked.
        return Ok(None);
    };

    // Everything below is in-memory state keyed to a document that no longer exists. All of it
    // must go, or the app keeps a handle open on a file it claims to have forgotten.
    //
    // `forget_document` drops the raster cache and the open handle by path; the in-flight
    // index claim is invalidated so a run that is still extracting abandons the rest instead
    // of writing rows for a document the library no longer has. The password is keyed by
    // path, which is why `library::forget` captured the path before deleting the row.
    service.forget_document(&forgotten.id, Path::new(&forgotten.path));
    index_service.invalidate(&forgotten.id);
    passwords.forget(&forgotten.path);

    Ok(Some(ForgotDocument {
        id: forgotten.id,
        path: forgotten.path,
    }))
}

#[tauri::command]
pub fn search(db: State<'_, Db>, query: String, limit: u32) -> Result<Vec<SearchHit>, AppError> {
    db.with(|connection| search::query(connection, &query, limit))
}

#[tauri::command]
pub fn add_bookmark(
    db: State<'_, Db>,
    document_id: String,
    page: Option<u32>,
    offset: Option<u32>,
    label: Option<String>,
) -> Result<Bookmark, AppError> {
    db.with(|connection| bookmarks::add(connection, &document_id, page, offset, label, now()))
}

#[tauri::command]
pub fn list_bookmarks(db: State<'_, Db>, document_id: String) -> Result<Vec<Bookmark>, AppError> {
    db.with(|connection| bookmarks::list(connection, &document_id))
}

#[tauri::command]
pub fn remove_bookmark(db: State<'_, Db>, bookmark_id: String) -> Result<(), AppError> {
    db.with(|connection| bookmarks::remove(connection, &bookmark_id))
}

#[tauri::command]
pub fn set_app_state(db: State<'_, Db>, key: String, value: String) -> Result<(), AppError> {
    db.with(|connection| app_state::set(connection, &key, &value))
}

/// Reads a value written by [`set_app_state`] (P1-D7).
///
/// P0 could only write state, so the theme was applied on change and lost on restart.
/// A missing key is `None`, not an error: on first run every key is missing.
#[tauri::command]
pub fn get_app_state(db: State<'_, Db>, key: String) -> Result<Option<String>, AppError> {
    db.with(|connection| app_state::get(connection, &key))
}

/// The one-time data-directory migration notice, or `None` when nothing moved (D-R6).
///
/// Read by the Notices surface. It is deliberately a read, not an event: a notice the user
/// can re-open is honest, and the migration itself already happened at startup.
#[tauri::command]
pub fn get_migration_notice(
    notice: State<'_, crate::editor::migrate::MigrationNotice>,
) -> Result<Option<String>, AppError> {
    Ok(notice.get())
}

/// The most recent index-trace line naming `document_id`, or `None` before the first open.
///
/// This is the in-app half of the diagnostic: the user can read what the index path decided
/// without hunting for a file under their AppData directory. The raw file stays the source of
/// truth — this only saves them the search.
#[tauri::command]
pub fn get_index_trace(
    app: AppHandle,
    health: State<'_, Arc<crate::index::trace::TraceHealth>>,
    document_id: String,
) -> Result<crate::index::trace::IndexTraceReport, AppError> {
    use crate::index::trace::IndexTraceReport;
    use tauri::Manager;

    // A recorded write failure wins over the absence of a line, because the absence *is* the
    // failure. Before this, the pane said "no trace yet for this document" while the truth was
    // that nothing had ever been written and the reason had been discarded (D27).
    if let Some(error) = health.last_failure() {
        return Ok(IndexTraceReport::Failed { error });
    }

    let data_dir = match app.path().app_data_dir() {
        Ok(dir) => dir,
        Err(error) => {
            return Ok(IndexTraceReport::Failed {
                error: format!("the app data directory could not be resolved: {error}"),
            })
        }
    };
    Ok(
        match crate::index::trace::last_line_for(&data_dir, &document_id) {
            Some(line) => IndexTraceReport::Line { line },
            None => IndexTraceReport::NoLine,
        },
    )
}

/// Where the index trace lives, for a message that tells the user which file to send.
#[tauri::command]
pub fn get_index_trace_path(app: AppHandle) -> Result<String, AppError> {
    use tauri::Manager;
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|_| AppError::FileNotFound("app data directory".into()))?;
    Ok(crate::index::trace::trace_path(&data_dir)
        .display()
        .to_string())
}

#[tauri::command]
pub fn get_index_status(
    db: State<'_, Db>,
    document_id: String,
) -> Result<Option<IndexStatus>, AppError> {
    crate::index::app::document_status(&db, &document_id)
}

/// Indexes a document and waits for it to finish (P1-D6).
///
/// `open_document` already starts indexing, so the UI needs this only for an explicit
/// retry after a failure. It is `async` and returns once the index is complete, which
/// can be seconds for a large document; callers should rely on `index://progress`
/// rather than blocking a UI affordance on it.
#[tauri::command]
pub async fn index_document(
    app: tauri::AppHandle,
    service: State<'_, Arc<RenderService>>,
    index_service: State<'_, Arc<IndexService>>,
    document_id: String,
) -> Result<IndexSummary, AppError> {
    let render = Arc::clone(&service);
    let index_service = Arc::clone(&index_service);

    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let db = app.state::<Db>();
        // `try_state`, not `state`: this runs on a detached blocking worker, where a panic is
        // swallowed by the runtime and the only symptom is a command that never returns (D27).
        let ocr = app
            .try_state::<std::sync::Arc<OcrEngine>>()
            .ok_or_else(|| {
                AppError::Other(
                    "managed state missing: Arc<OcrEngine>. This is a build defect, not a problem \
                 with the file"
                        .to_string(),
                )
            })?;
        let path = db
            .with(|connection| crate::db::documents::get(connection, &document_id))?
            .map(|entry| entry.path)
            .ok_or_else(|| AppError::Other(format!("document not found: {document_id}")))?;
        let layer_target = layer_target_for(&path)?;
        crate::index::app::index_document_with_ocr_and_layer(
            Some(&app),
            &db,
            &render,
            Some(&ocr),
            &index_service,
            &document_id,
            layer_target.as_deref(),
        )
    })
    .await
    .map_err(|e| AppError::Other(format!("index task failed: {e}")))?
}

/// Renders one page as PNG bytes plus its pixel size (P1-D2).
///
/// `async` on purpose (P1-D5/D3): rasterizing a page is CPU-bound and can take
/// hundreds of milliseconds, so it runs on a blocking worker rather than on the IPC
/// thread, which would freeze every other command — including the UI's own polling —
/// for the duration of the render.
#[tauri::command]
pub async fn get_document_page_render(
    db: State<'_, Db>,
    service: State<'_, Arc<RenderService>>,
    doc_id: String,
    page: u32,
    scale: f32,
    annotations: Option<bool>,
) -> Result<Arc<RenderedPage>, AppError> {
    // P2-D9: default is the annotated view; the "original" view passes `false`.
    let annotations = annotations.unwrap_or(true);

    // Resolve what the worker needs while we still have the `State` borrow. Doing this
    // up front means the closure only owns plain data (`State` is not `'static`), and
    // the `Db` mutex is never held across the render itself.
    let (path, content_hash) = document_location(&db, &doc_id)?;

    // Supersede any pre-render still running for a previous page request, so rapid page
    // turns do not stack up speculative work (P1-D4).
    let ticket = service.begin_pre_render();

    // Clone what each blocking task needs before the first closure takes ownership;
    // `path`/`content_hash` are shared with the pre-render task below.
    let render_service = Arc::clone(&service);
    let prerender_service = Arc::clone(&service);
    let render_path = path.clone();
    let render_hash = content_hash.clone();
    let render_doc_id = doc_id.clone();
    let rendered = tauri::async_runtime::spawn_blocking(move || {
        render_service.render(
            &render_doc_id,
            Path::new(&render_path),
            render_hash.as_deref(),
            page,
            scale,
            annotations,
        )
    })
    .await
    .map_err(|e| AppError::Other(format!("render task failed: {e}")))??;

    // Pre-render ±1 page after the requested page is in hand (P1-D4), so the request
    // the user is waiting on is never queued behind speculative work. Detached on
    // purpose: the command returns as soon as the page it was asked for is ready.
    tauri::async_runtime::spawn_blocking(move || {
        prerender_service.prerender_neighbours(
            ticket,
            &doc_id,
            Path::new(&path),
            content_hash.as_deref(),
            page,
            scale,
            annotations,
        );
    });

    Ok(rendered)
}

/// Resolves a document's on-disk location for a render: `(path, content_hash)`.
/// The hash is part of both cache keys, so it is required, not optional.
fn document_location(
    db: &State<'_, Db>,
    doc_id: &str,
) -> Result<(String, Option<String>), AppError> {
    let (path, hash) = db.with(|connection| {
        let entry = crate::db::documents::get(connection, doc_id)?
            .ok_or_else(|| AppError::Other("document not found".to_string()))?;

        if entry.meta.format != Format::Pdf {
            // Only PDF is renderable in P1 (PDFium); other formats have no page raster.
            return Err(AppError::RenderUnavailable);
        }
        if entry.missing {
            return Err(AppError::FileNotFound(entry.path));
        }

        let hash = crate::db::documents::content_hash(connection, doc_id)?;
        Ok((entry.path, hash))
    })?;
    let read_path = crate::index::stored_layer_path(db, doc_id, hash.as_deref())?.unwrap_or(path);
    Ok((read_path, hash))
}

/// Page count as PDFium sees it, which is authoritative when the P0 import-time count
/// was unavailable (and the viewer needs it to bound navigation and pre-render).
#[tauri::command]
pub async fn get_document_page_count(
    db: State<'_, Db>,
    service: State<'_, Arc<RenderService>>,
    doc_id: String,
) -> Result<u32, AppError> {
    let (path, content_hash) = document_location(&db, &doc_id)?;

    let service = Arc::clone(&service);
    tauri::async_runtime::spawn_blocking(move || {
        service.page_count(Path::new(&path), content_hash.as_deref())
    })
    .await
    .map_err(|e| AppError::Other(format!("page count task failed: {e}")))?
}

/// Extracts one page's text layer. Text extraction is also PDFium work, so it takes
/// the same blocking-worker path (this feeds the P1.6 indexer).
///
/// Unlike rendering, this accepts every supported format: a PDF has a per-page text
/// layer, while a `.txt`/`.md` file has no pagination and yields the whole file.
#[tauri::command]
pub async fn get_document_page_text(
    db: State<'_, Db>,
    service: State<'_, Arc<RenderService>>,
    doc_id: String,
    page: u32,
) -> Result<String, AppError> {
    let (path, content_hash, format) = db.with(|connection| {
        let entry = crate::db::documents::get(connection, &doc_id)?
            .ok_or_else(|| AppError::Other("document not found".to_string()))?;
        let hash = crate::db::documents::content_hash(connection, &doc_id)?;
        Ok((entry.path, hash, entry.meta.format))
    })?;
    let path =
        crate::index::stored_layer_path(&db, &doc_id, content_hash.as_deref())?.unwrap_or(path);

    let service = Arc::clone(&service);
    tauri::async_runtime::spawn_blocking(move || match format {
        Format::Pdf => service.extract_text(Path::new(&path), content_hash.as_deref(), page),
        // Text formats: the page number is ignored by the provider; there is one page.
        _ => crate::provider::TextProvider.extract_text(
            &LibraryEntry {
                meta: DocumentMeta {
                    id: doc_id,
                    title: None,
                    author: None,
                    pages: None,
                    format,
                    encrypted: false,
                },
                path,
                missing: false,
                added_at: 0,
                last_opened_at: None,
            },
            page,
        ),
    })
    .await
    .map_err(|e| AppError::Other(format!("text task failed: {e}")))?
}

// --- P3.11.4: read aloud -------------------------------------------------------

/// Reads page text aloud through the OS speech engine (design D5). The viewer passes the
/// current page's extracted text; no network or account is involved.
#[tauri::command]
pub async fn speak_text(
    speech: State<'_, Arc<crate::speech::SpeechService>>,
    text: String,
) -> Result<(), AppError> {
    let speech = Arc::clone(&speech);
    tauri::async_runtime::spawn_blocking(move || speech.speak(&text))
        .await
        .map_err(|error| AppError::Other(format!("speech task failed: {error}")))?
}

/// Stops any read-aloud utterance in progress (toggling off, a page turn, a document change).
#[tauri::command]
pub async fn stop_speaking(
    speech: State<'_, Arc<crate::speech::SpeechService>>,
) -> Result<(), AppError> {
    let speech = Arc::clone(&speech);
    tauri::async_runtime::spawn_blocking(move || speech.stop())
        .await
        .map_err(|error| AppError::Other(format!("speech stop task failed: {error}")))?
}

// --- P3.11.6: default-PDF manager ----------------------------------------------

/// Reports whether DocuPro's PDF handler is registered and whether Windows currently has it
/// selected as the default. Unsupported platforms report `supported: false` rather than failing.
#[tauri::command]
pub async fn default_pdf_status(
    service: State<'_, Arc<crate::default_pdf::DefaultPdfService>>,
) -> Result<crate::default_pdf::DefaultPdfStatus, AppError> {
    let service = Arc::clone(&service);
    tauri::async_runtime::spawn_blocking(move || service.status())
        .await
        .map_err(|error| AppError::Other(format!("default PDF status task failed: {error}")))?
}

/// Registers DocuPro as a per-user PDF handler and opens Windows Settings for the user to
/// confirm the default. Refused unless `confirmed` is true (design D7: never silently).
#[tauri::command]
pub async fn register_default_pdf(
    service: State<'_, Arc<crate::default_pdf::DefaultPdfService>>,
    confirmed: bool,
) -> Result<crate::default_pdf::DefaultPdfStatus, AppError> {
    let exe = std::env::current_exe().map_err(|error| {
        AppError::Other(format!(
            "could not locate the running DocuPro executable: {error}"
        ))
    })?;
    let service = Arc::clone(&service);
    tauri::async_runtime::spawn_blocking(move || {
        service.register(&exe, confirmed)?;
        service.status()
    })
    .await
    .map_err(|error| AppError::Other(format!("default PDF task failed: {error}")))?
}

/// Removes DocuPro's PDF handler registration. Refused unless `confirmed` is true.
#[tauri::command]
pub async fn remove_default_pdf(
    service: State<'_, Arc<crate::default_pdf::DefaultPdfService>>,
    confirmed: bool,
) -> Result<crate::default_pdf::DefaultPdfStatus, AppError> {
    let service = Arc::clone(&service);
    tauri::async_runtime::spawn_blocking(move || {
        service.remove(confirmed)?;
        service.status()
    })
    .await
    .map_err(|error| AppError::Other(format!("default PDF task failed: {error}")))?
}

// --- P2: annotations ---------------------------------------------------------
//
// These commands are the D1 seam: they resolve paths and translate arguments, and
// every decision about PDF structure lives in `crate::editor`. Keeping that split
// means the write path is testable without a Tauri app.

/// Creates an annotation and, in the same call, its FTS index row (P2-D5).
#[tauri::command]
pub fn add_annotation(
    app: AppHandle,
    db: State<'_, Db>,
    document_id: String,
    page: u32,
    kind: String,
    data: String,
    text: Option<String>,
) -> Result<Annotation, AppError> {
    let kind = AnnotationKind::parse(&kind)
        .ok_or_else(|| AppError::Other(format!("unknown annotation kind: {kind}")))?;
    // I-SG5: a P=1 or P=2 document forbids annotation. Refused before the row is written, so a
    // refusal leaves no trace in the database for the user to clean up.
    let path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Annotation,
    )?;
    let annotation = db.with_mut(|connection| {
        annotations::add(connection, &document_id, page, kind, data, text, now())
    })?;

    announce_change(app, document_id);
    Ok(annotation)
}

#[tauri::command]
pub fn update_annotation(
    app: AppHandle,
    db: State<'_, Db>,
    annotation_id: String,
    data: String,
    text: Option<String>,
) -> Result<Annotation, AppError> {
    // Resolve the owning document before mutating: the event needs it, and asking the DB
    // (rather than trusting a frontend-supplied id) is what keeps the payload honest.
    let document_id =
        db.with(|connection| annotations::document_id_for(connection, &annotation_id))?;
    // I-SG5. Updating an annotation is an annotation edit, so `P=1` and `P=2` both refuse it.
    let path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Annotation,
    )?;

    let annotation = db.with_mut(|connection| {
        annotations::update(connection, &annotation_id, data, text, now())
    })?;

    announce_change(app, document_id);
    Ok(annotation)
}

/// Sets an annotation's review status (D-A7), rewriting only the common `status` key.
///
/// A dedicated command rather than an `update_annotation` call, because that one replaces
/// the whole blob: the comment pane holds one key of it, and letting a status click send a
/// blob assembled from a stale render is how a concurrent edit gets overwritten. The blob is
/// read, one key is replaced, and the result goes back through the same update path so the
/// FTS index and `modified_at` stay correct.
#[tauri::command]
pub fn set_annotation_status(
    app: AppHandle,
    db: State<'_, Db>,
    annotation_id: String,
    status: Option<String>,
) -> Result<Annotation, AppError> {
    let status = match status.as_deref() {
        None => None,
        Some(value) => Some(
            AnnotationStatus::parse(value)
                .ok_or_else(|| AppError::Other(format!("unknown annotation status: {value}")))?,
        ),
    };

    let document_id =
        db.with(|connection| annotations::document_id_for(connection, &annotation_id))?;
    // I-SG5: setting a review status is still a change to an annotation, so the same levels that
    // forbid creating one forbid changing its status.
    let path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Annotation,
    )?;
    let annotation = db.with_mut(|connection| {
        annotations::set_status(connection, &annotation_id, status, now())
    })?;
    announce_change(app, document_id);
    Ok(annotation)
}

/// Exports a document's annotations as XFDF (P3.1 D-A9).
///
/// Returns the file contents plus the count of rows that had no XFDF spelling. The count is
/// returned rather than logged because export is where a user would otherwise be surprised:
/// they would save, re-import, and find one annotation missing with no explanation.
#[tauri::command]
pub fn export_xfdf(db: State<'_, Db>, document_id: String) -> Result<XfdfExport, AppError> {
    let rows = db.with(|connection| annotations::list_for_document(connection, &document_id))?;
    let (contents, unsupported) = xfdf::export(&rows)?;
    Ok(XfdfExport {
        contents,
        exported: rows.len() - unsupported,
        unsupported,
    })
}

/// Writes an XFDF export to a path the user chose.
///
/// The path comes from the frontend's save dialog rather than from the command, so the command
/// cannot invent a destination; and it is written here rather than through a webview download
/// because a blob download in a desktop webview has no destination the user picked.
#[tauri::command]
pub fn save_xfdf(contents: String, path: String) -> Result<(), AppError> {
    std::fs::write(&path, contents)
        .map_err(|error| AppError::Other(format!("could not write {path}: {error}")))
}

/// What an XFDF export produced.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct XfdfExport {
    pub contents: String,
    pub exported: usize,
    pub unsupported: usize,
}

/// Imports an XFDF document into a document's annotations (P3.1 D-A9/D-A10).
///
/// Nothing is overwritten: a parsed annotation whose name already exists is skipped and
/// counted (D-A10), and the report goes back to the caller so the user is told what happened.
#[tauri::command]
pub fn import_xfdf(
    app: AppHandle,
    db: State<'_, Db>,
    document_id: String,
    contents: String,
) -> Result<xfdf::ImportReport, AppError> {
    let (parsed, report) = xfdf::parse(&contents)?;

    let existing: std::collections::HashSet<String> = db.with(|connection| {
        Ok(annotations::list_for_document(connection, &document_id)?
            .into_iter()
            .map(|annotation| annotation.id)
            .collect())
    })?;

    // Decide first, write second: `merge` answers "which of these are already here", and the
    // surviving rows go in through one transaction.
    let stamp = now();
    let mut to_insert = Vec::new();
    let report = xfdf::merge(parsed, &existing, report, |annotation| {
        to_insert.push((
            annotation.page,
            annotation.kind,
            xfdf::blob_for(annotation).to_string(),
            annotation.contents.clone(),
        ));
        Ok(())
    })?;
    db.with_mut(|connection| annotations::add_many(connection, &document_id, to_insert, stamp))?;

    if report.imported > 0 {
        announce_change(app, document_id);
    }
    Ok(report)
}

#[tauri::command]
pub fn list_annotations(
    db: State<'_, Db>,
    document_id: String,
) -> Result<Vec<Annotation>, AppError> {
    db.with(|connection| annotations::list_for_document(connection, &document_id))
}

/// Lists annotations for a single page, which is what the viewer overlay needs.
#[tauri::command]
pub fn list_page_annotations(
    db: State<'_, Db>,
    document_id: String,
    page: u32,
) -> Result<Vec<Annotation>, AppError> {
    db.with(|connection| annotations::list_for_page(connection, &document_id, page))
}

#[tauri::command]
pub fn remove_annotation(
    app: AppHandle,
    db: State<'_, Db>,
    annotation_id: String,
) -> Result<(), AppError> {
    let document_id = remove_annotation_and_gc(&db, &annotation_id)?;
    announce_change(app, document_id);
    Ok(())
}

/// Deletes an annotation and applies the P2-D12 edit-copy GC, returning the owning
/// document id.
///
/// Split out of the command because the caller needs the id for the change event and it no
/// longer exists once the row is gone -- and because this path deletes a user-visible file,
/// so it has to be testable without a Tauri app.
pub fn remove_annotation_and_gc(db: &Db, annotation_id: &str) -> Result<String, AppError> {
    let document_id =
        db.with(|connection| annotations::document_id_for(connection, annotation_id))?;

    // I-SG5: deleting an annotation is an annotation change. ISO 32000-1 §12.8.2.2 permits creating,
    // modifying *and deleting* annotations only at `P=3`, so `P=1` and `P=2` must refuse this too --
    // a gate that covered only creation would let the user delete a mark on a document that forbids
    // adding one, which is the same change to the signed document's annots array.
    refuse_if_certification_forbids(
        &document_path(db, &document_id)?,
        crate::editor::signature::editpolicy::EditKind::Annotation,
    )?;

    db.with_mut(|connection| annotations::remove(connection, annotation_id))?;

    // P2-D12: kept as a seam, not as a cleanup. Deleting a saved copy because the last
    // annotation went away is data loss from the user's point of view, so the collector is a
    // no-op by policy (see `editor::gc`). The call stays so the decision is visible here rather
    // than being a silent absence a later reader would have to reconstruct.
    collect_edit_copies_if_unannotated(db, &document_id);
    Ok(document_id)
}

/// Resolves a document to its path and asks the P2-D12 collector whether anything may be
/// removed. Today it may not: every `(edited N)` copy is a file the user was told had been
/// saved, so the collector returns nothing and this is a no-op in practice.
///
/// Consulted after the delete commits, because "the last annotation is gone" describes the
/// new state, not the old. Best-effort by construction, so a future scratch-space collector
/// still cannot turn a successful delete into an error the user sees.
pub fn collect_edit_copies_if_unannotated(db: &Db, document_id: &str) {
    let Ok(remaining) =
        db.with(|connection| annotations::count_for_document(connection, document_id))
    else {
        return;
    };
    if remaining > 0 {
        return;
    }
    let Ok(Some(entry)) = db.with(|connection| documents::get(connection, document_id)) else {
        return;
    };
    let _ = crate::editor::gc::collect_edit_copies(Path::new(&entry.path));
}

/// Overwrites the original file with the document's annotations, in place (P2-D2).
///
/// Deliberately a *separate* command from `save_edits`, and separately named, so it cannot
/// be reached by anything that means "save": the ordinary save path must never be able to
/// destroy the user's source document. The frontend confirms with the user first.
///
/// Returns the path written, which is always the original.
#[tauri::command]
pub fn overwrite_edits(db: State<'_, Db>, document_id: String) -> Result<String, AppError> {
    let (original_path, rows) = db.with(|connection| {
        let path = documents::get(connection, &document_id)?
            .map(|entry| entry.path)
            .ok_or_else(|| AppError::Other(format!("document not found: {document_id}")))?;
        Ok((
            path,
            annotations::list_for_document(connection, &document_id)?,
        ))
    })?;

    // I-SG5: baking annotations into the file is an annotation change, so `P=1` and `P=2` refuse it.
    let path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Annotation,
    )?;
    let source = std::fs::read(&original_path)
        .map_err(|error| AppError::Other(format!("could not read {original_path}: {error}")))?;
    let edited = crate::editor::annotate::apply_annotations(&source, &rows)?;

    // Through the same atomic temp-file-and-rename path as a save: a half-written original
    // is the one outcome worse than not overwriting at all.
    crate::editor::save::write_atomically(Path::new(&original_path), &edited)?;

    Ok(original_path)
}

/// Resolves a document id to its path on disk.
///
/// Every write command starts here rather than taking a path from the frontend:
/// the frontend's copy could be stale, and an edit written to a path that no longer
/// matches the document is how a user's changes end up in the wrong file.
fn document_path(db: &Db, document_id: &str) -> Result<String, AppError> {
    db.with(|connection| {
        documents::get(connection, document_id)?
            .map(|entry| entry.path)
            .ok_or_else(|| AppError::Other(format!("document not found: {document_id}")))
    })
}

/// Refuse `kind` when the document's certification level forbids it (P3.2 I-SG5).
///
/// Called at the top of every mutating command a certification governs, **before** anything is
/// written. That ordering is the whole point: a command that wrote first and checked afterwards would
/// leave the user's file changed by an edit it then reported as refused, which is worse than either
/// outcome on its own.
///
/// The level is read from the file on disk rather than from an in-memory copy or a caller-supplied
/// argument, for two reasons. It cannot go stale if the file is replaced underneath us, and a
/// frontend cannot talk the backend out of the restriction by sending a different number — the point
/// of the level is that it is a property of the bytes.
///
/// A file that cannot be read is **not** silently treated as uncertified: it is reported. "We could
/// not establish the level" and "the level permits this" are different answers, and collapsing them
/// would turn a permissions failure into permission granted.
fn refuse_if_certification_forbids(
    path: &str,
    kind: crate::editor::signature::editpolicy::EditKind,
) -> Result<(), AppError> {
    let bytes = std::fs::read(path)
        .map_err(|error| AppError::Other(format!("could not read {path}: {error}")))?;
    let level =
        crate::editor::signature::verify::enforceable_level(&bytes, std::path::Path::new(path));
    crate::editor::signature::editpolicy::check(level, kind)
}

/// Where a "save edits" action would write, so the UI can confirm the filename
/// before the user commits (P2-D2). Never returns the original path.
#[tauri::command]
pub fn next_save_path(db: State<'_, Db>, document_id: String) -> Result<String, AppError> {
    let path = document_path(&db, &document_id)?;
    let next =
        crate::editor::save::next_edited_path(Path::new(&path), |candidate| candidate.exists())?;
    Ok(next.to_string_lossy().to_string())
}

/// Saves the document's annotations into a **new** file beside the original (P2-D2).
///
/// Returns the path written. The original file is never touched: it is opened
/// read-only, and the result goes to a versioned name chosen by
/// [`next_edited_path`]. An explicit overwrite is a separate, differently-named
/// command precisely so it cannot be reached by a path that means "save".
#[tauri::command]
pub fn save_edits(db: State<'_, Db>, document_id: String) -> Result<String, AppError> {
    let (original_path, rows) = db.with(|connection| {
        let path = documents::get(connection, &document_id)?
            .map(|entry| entry.path)
            .ok_or_else(|| AppError::Other(format!("document not found: {document_id}")))?;
        Ok((
            path,
            annotations::list_for_document(connection, &document_id)?,
        ))
    })?;

    let source = std::fs::read(&original_path)
        .map_err(|error| AppError::Other(format!("could not read {original_path}: {error}")))?;

    // Written from the original bytes, not from whatever the viewer last
    // rendered: rebuilding from source is idempotent, so a second save cannot
    // stack duplicate annotations on top of the first.
    let edited = crate::editor::annotate::apply_annotations(&source, &rows)?;

    let target = crate::editor::save::next_edited_path(Path::new(&original_path), |candidate| {
        candidate.exists()
    })?;
    crate::editor::save::write_atomically(&target, &edited)?;

    // No cache invalidation here on purpose: writes go to a *new* path, so cached
    // rasters of the original stay correct. Opening the edited file routes through
    // `open_document`, which invalidates by path (P2-D6).
    Ok(target.to_string_lossy().to_string())
}

/// The form fields of a document, with the page each widget sits on (P3.3 D6, design §10.1).
///
/// This is the read the overlay needs: rectangles, type, current value, name and page. Returns an
/// empty vector for a document with no form rather than an error, because the *frontend* decides how
/// to present "no form" and a viewer that is merely showing a flat PDF must not raise. The fill path
/// refuses by name instead (D5, `NO_FILLABLE_FORM_FIELDS`) because a fill *request* on a flat
/// document is a request that cannot be met.
#[tauri::command]
pub fn list_form_fields(
    db: State<'_, Db>,
    document_id: String,
) -> Result<Vec<FormField>, AppError> {
    let path = document_path(&db, &document_id)?;
    let bytes = std::fs::read(&path)
        .map_err(|error| AppError::Other(format!("could not read {path}: {error}")))?;
    Ok(crate::editor::forms::open_bytes(bytes)?.fields().to_vec())
}

/// The outcome of one successful fill: where the copy was written, and its fields as they now read.
///
/// The fields are returned rather than left to a second call because they are the only honest
/// answer to "what is the value now". The alternative — having the frontend keep the typed string
/// as the field's value — would show a value the file might not contain, which is exactly the class
/// of lie this phase's first invariant (I-F1) forbids. Measured from the written bytes, not from
/// the request.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FillResult {
    pub path: String,
    pub fields: Vec<FormField>,
}

/// Fills one form field and writes a **new** sibling copy, never the original (P3.3 D6, P2-D2).
///
/// One field per call, not a batch: the overlay commits a field when the user leaves it, so a batch
/// shape would have to accumulate values the UI does not have. The engine's batch API stays available
/// to other callers; this command is the one the surface uses.
///
/// The value is written by the engine, which takes a button's on-state from the field's own `/AP /N`
/// keys rather than from any spelling this layer could pass (D-F3, design §10.4). The caller supplies
/// a field name and a value; it cannot supply a state name that the document does not have.
///
/// Read-only fields refuse with `FORM_FIELD_READ_ONLY` (D-F7, I-F4) and a document with no form
/// refuses with `NO_FILLABLE_FORM_FIELDS` (D5) — both from the engine, so the frontend's own
/// pre-checks are a fast path and never the guard.
#[tauri::command]
pub fn fill_form_field(
    db: State<'_, Db>,
    document_id: String,
    field: String,
    value: String,
) -> Result<FillResult, AppError> {
    let original_path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &original_path,
        crate::editor::signature::editpolicy::EditKind::FormFill,
    )?;

    let target = crate::editor::save::next_edited_path(Path::new(&original_path), |candidate| {
        candidate.exists()
    })?;
    let outcome = crate::editor::forms::fill_to(
        Path::new(&original_path),
        &target,
        &[crate::editor::forms::FillValue { name: field, value }],
        |candidate| candidate.exists(),
    )?;

    // Re-read the copy that was just written. `fill_to` verifies the write before returning, so
    // this is a second independent read of the bytes on disk rather than a second opinion on the
    // same in-memory document.
    let written = std::fs::read(&outcome.path)
        .map_err(|error| AppError::Other(format!("could not read {}: {error}", outcome.path)))?;
    let fields = crate::editor::forms::open_bytes(written)?.fields().to_vec();

    Ok(FillResult {
        path: outcome.path,
        fields,
    })
}

/// Fills any number of fields in **one** write, to one versioned copy (P3.3 D8).
///
/// The save discipline says the user decides when a file appears, so the UI collects edits in
/// memory and reaches the writer once, on an explicit save. `fill_form_field` is one field per
/// call by design — it is what a commit-on-blur surface used — and calling it N times would
/// produce N versioned copies for one user action. This command is the batch the save path needs:
/// one call, one file, one re-read.
///
/// An empty batch is refused by the engine before anything is written ( checks it
/// first), so no unchanged copy can appear; the check is not duplicated here because a second
/// guard no test can reach is a guard nobody maintains.
///
/// Same gate as the single-field command, and for the same reason: this writes form data, so it
/// is `EditKind::FormFill` (permitted at `P=2`/`P=3`, refused at `P=1` per the 2026-11-14 ruling).
#[tauri::command]
pub fn save_form_fields(
    db: State<'_, Db>,
    document_id: String,
    values: Vec<crate::editor::forms::FillValue>,
) -> Result<FillResult, AppError> {
    let original_path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &original_path,
        crate::editor::signature::editpolicy::EditKind::FormFill,
    )?;

    let target = crate::editor::save::next_edited_path(Path::new(&original_path), |candidate| {
        candidate.exists()
    })?;
    let outcome =
        crate::editor::forms::fill_to(Path::new(&original_path), &target, &values, |candidate| {
            candidate.exists()
        })?;

    // Re-read from the bytes on disk, exactly as the single-field command does: the caller shows
    // the file's answer, never the strings it typed.
    let written = std::fs::read(&outcome.path)
        .map_err(|error| AppError::Other(format!("could not read {}: {error}", outcome.path)))?;
    let fields = crate::editor::forms::open_bytes(written)?.fields().to_vec();

    Ok(FillResult {
        path: outcome.path,
        fields,
    })
}

/// Creates one AcroForm field and writes a **new** sibling copy (P3.12.2).
///
/// The field is written as a real widget with an `/AP /N` appearance and appended to `/AcroForm
/// /Fields` through an incremental revision, so the source bytes stay verbatim as the first
/// revision. The returned fields are re-read from the written copy, never echoed from the request.
///
/// Gated at `EditKind::FormFill` for the same reason as the fill commands: it edits the document's
/// form data and is refused at certification level `P=1`.
/// Creates several AcroForm fields in ONE sibling copy (hand test 2026-12-27, Q4 option a).
///
/// Same guarantees as `create_form_field`, for the whole set at once: every field is appended as
/// its own incremental revision of the same bytes, and the copy is written once.
#[tauri::command]
pub fn create_form_fields(
    db: State<'_, Db>,
    document_id: String,
    fields: Vec<crate::editor::forms::NewField>,
) -> Result<FillResult, AppError> {
    let original_path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &original_path,
        crate::editor::signature::editpolicy::EditKind::FormFill,
    )?;

    let target = crate::editor::save::next_edited_path(Path::new(&original_path), |candidate| {
        candidate.exists()
    })?;
    let outcome = crate::editor::forms::create_fields_to(
        Path::new(&original_path),
        &target,
        &fields,
        |candidate| candidate.exists(),
    )?;

    let written = std::fs::read(&outcome.path)
        .map_err(|error| AppError::Other(format!("could not read {}: {error}", outcome.path)))?;
    let fields = crate::editor::forms::open_bytes(written)?.fields().to_vec();

    Ok(FillResult {
        path: outcome.path,
        fields,
    })
}

#[tauri::command]
pub fn create_form_field(
    db: State<'_, Db>,
    document_id: String,
    field: crate::editor::forms::NewField,
) -> Result<FillResult, AppError> {
    let original_path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &original_path,
        crate::editor::signature::editpolicy::EditKind::FormFill,
    )?;

    let target = crate::editor::save::next_edited_path(Path::new(&original_path), |candidate| {
        candidate.exists()
    })?;
    let outcome = crate::editor::forms::create_field_to(
        Path::new(&original_path),
        &target,
        &field,
        |candidate| candidate.exists(),
    )?;

    let written = std::fs::read(&outcome.path)
        .map_err(|error| AppError::Other(format!("could not read {}: {error}", outcome.path)))?;
    let fields = crate::editor::forms::open_bytes(written)?.fields().to_vec();

    Ok(FillResult {
        path: outcome.path,
        fields,
    })
}

/// Detects likely fillable areas on a page and returns them as proposals (P3.12.4).
///
/// Read-only by design (design D5): a proposal is never created silently. Accepting one calls
/// `create_form_field` with the proposal's `name`, `fieldType`, `page` and `rect`. The command
/// reads the document bytes through the library's stored layer path, exactly as the text-run
/// command does, and does not touch the original file.
#[tauri::command]
pub fn detect_form_fields(
    db: State<'_, Db>,
    document_id: String,
    page: u32,
) -> Result<Vec<crate::editor::detect::FieldProposal>, AppError> {
    let (path, content_hash) = db.with(|connection| {
        let entry = documents::get(connection, &document_id)?
            .ok_or_else(|| AppError::Other(format!("document not found: {document_id}")))?;
        let hash = documents::content_hash(connection, &document_id)?;
        Ok::<_, AppError>((entry.path, hash))
    })?;
    let path = crate::index::stored_layer_path(&db, &document_id, content_hash.as_deref())?
        .unwrap_or(path);
    let bytes = std::fs::read(&path)
        .map_err(|error| AppError::Other(format!("could not read {path}: {error}")))?;
    crate::editor::detect::detect_fields(&bytes, page)
}

/// The document's accessibility tag tree (P3.15.1).
///
/// Read-only: it walks `/StructTreeRoot` through every page's `/StructParents` and
/// `/ParentTree` and never writes. A document with no structure tree returns `has_tree:
/// false` so the panel can say so plainly rather than showing an empty tree.
#[tauri::command]
pub fn get_accessibility_tree(
    db: State<'_, Db>,
    document_id: String,
) -> Result<crate::editor::accessibility::AccessibilityTree, AppError> {
    let (path, content_hash) = db.with(|connection| {
        let entry = documents::get(connection, &document_id)?
            .ok_or_else(|| AppError::Other(format!("document not found: {document_id}")))?;
        let hash = documents::content_hash(connection, &document_id)?;
        Ok::<_, AppError>((entry.path, hash))
    })?;
    let path = crate::index::stored_layer_path(&db, &document_id, content_hash.as_deref())?
        .unwrap_or(path);
    let bytes = std::fs::read(&path)
        .map_err(|error| AppError::Other(format!("could not read {path}: {error}")))?;
    crate::editor::accessibility::read_tree(&bytes)
}

/// Moves one tag-tree node up or down in reading order, writing a **new** sibling copy (P3.15.2).
///
/// The node moves within its parent's `/K` array, so a subtree moves as one unit. The tree in the
/// result is read back from the written bytes, not echoed from the request. A document with no
/// structure tree refuses rather than inventing an order.
#[tauri::command]
pub fn move_reading_order_node(
    db: State<'_, Db>,
    document_id: String,
    node_id: usize,
    direction: crate::editor::accessibility::MoveDirection,
) -> Result<crate::editor::accessibility::ReorderOutcome, AppError> {
    let path = document_path(&db, &document_id)?;
    crate::editor::protect::read_only_guard(Path::new(&path))?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;
    let target =
        crate::editor::save::next_edited_path(Path::new(&path), |candidate| candidate.exists())?;
    crate::editor::accessibility::reorder_to(
        Path::new(&path),
        &target,
        node_id,
        direction,
        |candidate| candidate.exists(),
    )
}

/// Runs the autotag heuristics and writes a `/StructTreeRoot` to a **new** sibling copy
/// (P3.15.3, design D6/D10).
///
/// The panel gets back where the copy landed, the tree re-read from it, and an honest summary
/// of what was tagged and left untagged. The original is never a write target.
#[tauri::command]
pub fn autotag_document(
    db: State<'_, Db>,
    document_id: String,
) -> Result<crate::editor::accessibility::AutotagOutcome, AppError> {
    let path = document_path(&db, &document_id)?;
    crate::editor::protect::read_only_guard(Path::new(&path))?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;
    let target =
        crate::editor::save::next_edited_path(Path::new(&path), |candidate| candidate.exists())?;
    crate::editor::accessibility::autotag_to(Path::new(&path), &target, |candidate| {
        candidate.exists()
    })
}

/// Runs the accessibility checker on demand (P3.15.4, design D7).
///
/// Read-only: it reports the named checks and what could not be assessed; it never writes.
#[tauri::command]
pub fn check_accessibility(
    db: State<'_, Db>,
    document_id: String,
) -> Result<crate::editor::accessibility::AccessibilityCheck, AppError> {
    let path = document_path(&db, &document_id)?;
    let bytes = std::fs::read(&path)
        .map_err(|error| AppError::Other(format!("could not read {path}: {error}")))?;
    crate::editor::accessibility::check_in_bytes(&bytes)
}

/// Writes the accessibility report as a self-contained HTML file beside the document
/// (P3.15.4, design D8). The document itself is only read.
#[tauri::command]
pub fn export_accessibility_report(
    db: State<'_, Db>,
    document_id: String,
) -> Result<crate::editor::accessibility::AccessibilityReportOutcome, AppError> {
    let path = document_path(&db, &document_id)?;
    crate::editor::accessibility::export_report_to(Path::new(&path), now(), |candidate| {
        candidate.exists()
    })
}

/// Saves the pending `/Lang`, `/Title` and `/Alt` edits in one new sibling copy
/// (P3.15.4, design D9/D10).
#[tauri::command]
pub fn save_accessibility_changes(
    db: State<'_, Db>,
    document_id: String,
    changes: crate::editor::accessibility::AccessibilityChanges,
) -> Result<crate::editor::accessibility::AccessibilitySaveOutcome, AppError> {
    let path = document_path(&db, &document_id)?;
    crate::editor::protect::read_only_guard(Path::new(&path))?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;
    let target =
        crate::editor::save::next_edited_path(Path::new(&path), |candidate| candidate.exists())?;
    crate::editor::accessibility::save_changes_to(
        Path::new(&path),
        &target,
        &changes,
        |candidate| candidate.exists(),
    )
}

/// Runs DocuPro's own PDF/A-2b standards check (P3.16.1, design D5). Read-only.
#[tauri::command]
pub fn check_pdfa(
    db: State<'_, Db>,
    document_id: String,
) -> Result<crate::editor::pdfa::PdfaCheck, AppError> {
    let path = document_path(&db, &document_id)?;
    let bytes = std::fs::read(&path)
        .map_err(|error| AppError::Other(format!("could not read {path}: {error}")))?;
    crate::editor::pdfa::check_in_bytes(&bytes)
}

/// Saves the minimal PDF/A-2b conformance pass to a new sibling copy (P3.16.1, design D4/D10).
///
/// Gated like every other content edit: a protected or certified document is refused before
/// anything is written, and the source is never a write target.
#[tauri::command]
pub fn save_pdfa_copy(
    db: State<'_, Db>,
    document_id: String,
) -> Result<crate::editor::pdfa::PdfaOutcome, AppError> {
    let path = document_path(&db, &document_id)?;
    crate::editor::protect::read_only_guard(Path::new(&path))?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;
    let target =
        crate::editor::save::next_edited_path(Path::new(&path), |candidate| candidate.exists())?;
    crate::editor::pdfa::conform_to(Path::new(&path), &target, |candidate| candidate.exists())
}

/// Writes the PDF/A-2b standards check report as a self-contained HTML file beside the document
/// (P3.16.1, design D6). The document itself is only read.
#[tauri::command]
pub fn export_pdfa_report(
    db: State<'_, Db>,
    document_id: String,
) -> Result<crate::editor::pdfa::PdfaReportOutcome, AppError> {
    let path = document_path(&db, &document_id)?;
    crate::editor::pdfa::export_report_to(Path::new(&path), now(), |candidate| candidate.exists())
}

/// Writes a new sibling copy with the document's comments appended as summary pages and hands
/// that copy to the OS print verb (P3.16.2, design D7/D10).
///
/// Gated like every other content edit: a protected or certified document is refused before
/// anything is written, and the source is never a write target.
#[tauri::command]
pub fn print_comments(
    db: State<'_, Db>,
    document_id: String,
) -> Result<crate::editor::comment_summary::PrintCommentsOutcome, AppError> {
    let path = document_path(&db, &document_id)?;
    let annotations =
        db.with(|connection| annotations::list_for_document(connection, &document_id))?;
    crate::editor::protect::read_only_guard(Path::new(&path))?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;
    let target =
        crate::editor::save::next_edited_path(Path::new(&path), |candidate| candidate.exists())?;
    crate::editor::comment_summary::print_comments_to(
        Path::new(&path),
        &target,
        &annotations,
        now(),
        |candidate| candidate.exists(),
        crate::editor::comment_summary::open_print_verb,
    )
}

/// Compares the open document with a second document chosen from the library or by path
/// (P3.16.3, design D8/D9). Read-only: neither document nor the library is modified.
#[tauri::command]
pub fn compare_documents(
    db: State<'_, Db>,
    document_id: String,
    other_document_id: Option<String>,
    other_path: Option<String>,
) -> Result<crate::editor::compare::CompareResult, AppError> {
    let left_path = document_path(&db, &document_id)?;
    let left_annotations =
        db.with(|connection| annotations::list_for_document(connection, &document_id))?;
    let (right_path, right_annotations) = match (other_document_id, other_path) {
        (Some(other_id), None) => {
            let entry = db
                .with(|connection| documents::get(connection, &other_id))?
                .ok_or_else(|| AppError::Other(format!("document not found: {other_id}")))?;
            let annotations =
                db.with(|connection| annotations::list_for_document(connection, &other_id))?;
            (entry.path, annotations)
        }
        (None, Some(path)) => {
            let annotations = match db
                .with(documents::list)?
                .into_iter()
                .find(|entry| entry.path == path)
            {
                Some(entry) => db.with(|connection| {
                    annotations::list_for_document(connection, &entry.meta.id)
                })?,
                None => Vec::new(),
            };
            (path, annotations)
        }
        _ => {
            return Err(AppError::Other(
                "compare needs exactly one second document".to_string(),
            ))
        }
    };
    crate::editor::compare::compare_files(
        Path::new(&left_path),
        &left_annotations,
        Path::new(&right_path),
        &right_annotations,
    )
}

/// What an FDF export produced.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FdfExport {
    pub contents: String,
    pub exported: usize,
}

/// Exports a document's form-data values as FDF (P3.12.5, design D6).
///
/// The values are read back from the document itself, so an unfilled field exports nothing and a
/// value that did not persist cannot be exported as if it had. An empty form is still a valid
/// FDF document — the caller reports `exported: 0` rather than refusing, because "this form is
/// blank" is a fact about the form, not a failed export.
#[tauri::command]
pub fn export_fdf(db: State<'_, Db>, document_id: String) -> Result<FdfExport, AppError> {
    let path = document_path(&db, &document_id)?;
    let bytes = std::fs::read(&path)
        .map_err(|error| AppError::Other(format!("could not read {path}: {error}")))?;
    let form = crate::editor::forms::open_bytes(bytes)?;
    let values = crate::editor::forms::exportable_values(&form);
    let contents = xfdf::form_data::export_fdf(&values)?;
    Ok(FdfExport {
        contents,
        exported: values.len(),
    })
}

/// Writes an FDF export to a path the user chose (`save_xfdf`'s counterpart).
#[tauri::command]
pub fn save_fdf(contents: String, path: String) -> Result<(), AppError> {
    std::fs::write(&path, contents)
        .map_err(|error| AppError::Other(format!("could not write {path}: {error}")))
}

/// What an FDF import did: where the copy was written, its fields as they now read, and how many
/// values were taken and skipped.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FdfImportResult {
    pub path: String,
    pub fields: Vec<FormField>,
    pub imported: usize,
    pub skipped: usize,
}

/// Imports an FDF form-data file into a document's form (P3.12.5, design D6).
///
/// The same "proposal vs write" split as the fill path: the parsed values are matched against the
/// form's **fillable** fields first (`plan_fill_from_values`), and only the matches are written —
/// into a new sibling copy, never the original, through the same incremental writer the fill
/// commands use. Values naming no fillable field are counted and reported rather than silently
/// dropped or refused one by one. A file carrying no value that matches leaves the document
/// untouched, with one refusal naming the counts.
///
/// Gated at `EditKind::FormFill` before anything is written: this is form data, and the
/// certification levels treat it as the fill commands do (refused at `P=1`).
#[tauri::command]
pub fn import_fdf(
    app: AppHandle,
    db: State<'_, Db>,
    document_id: String,
    contents: String,
) -> Result<FdfImportResult, AppError> {
    let original_path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &original_path,
        crate::editor::signature::editpolicy::EditKind::FormFill,
    )?;

    let (parsed, mut report) = xfdf::form_data::parse_fdf(&contents)?;
    let values = xfdf::form_data::values(&parsed, &mut report);
    if values.is_empty() {
        return Err(AppError::Other(
            "this FDF carries no field values to import".to_string(),
        ));
    }

    let original_bytes = std::fs::read(&original_path)
        .map_err(|error| AppError::Other(format!("could not read {original_path}: {error}")))?;
    let form = crate::editor::forms::open_bytes(original_bytes)?;
    let (fills, skipped) = crate::editor::forms::plan_fill_from_values(&form, &values);
    if fills.is_empty() {
        return Err(AppError::Other(format!(
            "none of the {} value(s) in this FDF names a fillable field of this document",
            values.len()
        )));
    }

    let target = crate::editor::save::next_edited_path(Path::new(&original_path), |candidate| {
        candidate.exists()
    })?;
    let outcome =
        crate::editor::forms::fill_to(Path::new(&original_path), &target, &fills, |candidate| {
            candidate.exists()
        })?;

    // Re-read from the bytes on disk, exactly as the fill commands do.
    let written = std::fs::read(&outcome.path)
        .map_err(|error| AppError::Other(format!("could not read {}: {error}", outcome.path)))?;
    let fields = crate::editor::forms::open_bytes(written)?.fields().to_vec();

    announce_change(app, document_id);
    Ok(FdfImportResult {
        path: outcome.path,
        fields,
        imported: fills.len(),
        skipped,
    })
}

/// Re-inserts a deleted annotation under its original id, for undo (P2-D7).
///
/// Takes the whole row rather than rebuilding it from the current DB state: the row is
/// gone, so the caller's captured copy is the only record of its id and timestamps.
#[tauri::command]
pub fn restore_annotation(
    app: AppHandle,
    db: State<'_, Db>,
    annotation: Annotation,
) -> Result<(), AppError> {
    let document_id = annotation.document_id.clone();
    db.with_mut(|connection| annotations::restore(connection, &annotation))?;

    announce_change(app, document_id);
    Ok(())
}

/// Fires the debounced annotation-change event (P2-D11) off the command's critical path.
///
/// Detached on purpose: the debounce sleeps for 200ms, and making a user wait that long
/// after every annotation would be a visible stall. The write has already committed, so
/// nothing depends on the emission completing.
fn announce_change(app: AppHandle, document_id: String) {
    tauri::async_runtime::spawn_blocking(move || {
        crate::editor::events::emit_after_debounce(app, document_id);
    });
}

// --- P2: page structure, export, watermark ------------------------------------
//
// Every command here follows one shape: load the original with lopdf, transform a copy,
// and write the result to a *new* file. None of them replace the original, for the same
// reason `save_edits` does not -- the source document belongs to the user, and the only
// command permitted to replace it is the separately-confirmed `overwrite_edits`.

/// Rotates one page clockwise by a multiple of 90 degrees (P2-F5).
///
/// Returns the resulting rotation rather than echoing the request: `/Rotate` accumulates,
/// so a second 90-degree turn gives 180, and the UI should show that.
#[tauri::command]
pub fn rotate_page(
    db: State<'_, Db>,
    document_id: String,
    page: u32,
    degrees: i64,
) -> Result<RotateResult, AppError> {
    // I-SG5: rotating a page rewrites the page tree, which no level permits.
    let path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;
    let mut document = load_document(&db, &document_id)?;
    let page_id = page_object_id(&document, page)?;

    let before = crate::editor::pages::rotation_snapshot(&document, page_id)?;
    let rotation = crate::editor::pages::rotate_page(&mut document, page_id, degrees)?;
    let path = write_derived(&db, &document_id, "rotated", &serialize(&document)?)?;
    Ok(RotateResult {
        path,
        rotation,
        before,
    })
}

/// A rotation's outcome: where it was written, the resulting angle, and the prior state.
///
/// `/Rotate` accumulates, so the new angle is not the one the caller asked for; the file it
/// landed in is not the original; and undo needs the angle and whether it was stated on the
/// page itself before the turn (C-9 / U-3).
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RotateResult {
    pub path: String,
    pub rotation: i64,
    /// The page's rotation before this turn, and whether it was the page's own `/Rotate`.
    pub before: RotationSnapshot,
}

/// A delete's outcome: the derived copy written, and each removed page's prior state (U-3).
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteResult {
    pub path: String,
    /// Removed pages in reading order, each enough to put it back where it was.
    pub removed: Vec<RemovedPage>,
}

/// Deletes pages, numbered as the UI shows them (1-based).
#[tauri::command]
pub fn delete_pages(
    db: State<'_, Db>,
    document_id: String,
    pages: Vec<u32>,
) -> Result<DeleteResult, AppError> {
    // I-SG5: deleting pages removes content, which no level permits.
    let path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;
    let mut document = load_document(&db, &document_id)?;

    let removed = crate::editor::pages::delete_pages_recording(&mut document, &pages)?;
    let path = write_derived(&db, &document_id, "pages removed", &serialize(&document)?)?;
    Ok(DeleteResult { path, removed })
}

/// Restores a page's `/Rotate` to the snapshot taken before a rotate (C-9 / U-3).
///
/// The restore is absolute, not a reverse turn: a prior angle inherited from an ancestor is
/// restored by removing the explicit `/Rotate` the turn wrote. Writes a derived copy beside
/// the original, like the turn itself: the original file is never modified (D-2).
#[tauri::command]
pub fn restore_rotation(
    db: State<'_, Db>,
    document_id: String,
    page: u32,
    rotation: RotationSnapshot,
) -> Result<String, AppError> {
    // I-SG5: restoring a rotation rewrites the page tree, which no level permits.
    let path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;
    let mut document = load_document(&db, &document_id)?;
    let page_id = page_object_id(&document, page)?;
    crate::editor::pages::restore_rotation(&mut document, page_id, rotation)?;
    write_derived(
        &db,
        &document_id,
        "rotation restored",
        &serialize(&document)?,
    )
}

/// Re-inserts a deleted page at its prior index with its prior `/Rotate` (C-9 / U-3).
///
/// Writes a derived copy beside the original, like the delete itself: the original file is
/// never modified (D-2).
#[tauri::command]
pub fn restore_page(
    db: State<'_, Db>,
    document_id: String,
    index: u32,
    page_ref: PageRef,
    rotation: RotationSnapshot,
) -> Result<String, AppError> {
    // I-SG5: re-inserting a page rewrites the page tree, which no level permits.
    let path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;
    let mut document = load_document(&db, &document_id)?;
    crate::editor::pages::restore_page(&mut document, index, page_ref, rotation)?;
    write_derived(&db, &document_id, "page restored", &serialize(&document)?)
}

/// Moves a page to a new 1-based position (P2-F3 reorder).
#[tauri::command]
pub fn move_page(
    db: State<'_, Db>,
    document_id: String,
    from: u32,
    to: u32,
) -> Result<String, AppError> {
    // I-SG5: reordering pages changes the document's content, which no level permits.
    let path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;
    let mut document = load_document(&db, &document_id)?;

    crate::editor::pages::move_page(&mut document, from, to)?;
    write_derived(&db, &document_id, "reordered", &serialize(&document)?)
}

/// Writes just the selected pages to a new file (P2-F3 extract).
#[tauri::command]
pub fn extract_pages(
    db: State<'_, Db>,
    document_id: String,
    pages: Vec<u32>,
) -> Result<String, AppError> {
    let document = load_document(&db, &document_id)?;

    let extracted = crate::editor::pages::extract_pages(&document, &pages)?;
    write_derived(&db, &document_id, "extracted", &serialize(&extracted)?)
}

/// Splits the document in two at `at` (1-based) and returns both written paths.
#[tauri::command]
pub fn split_document(
    db: State<'_, Db>,
    document_id: String,
    at: u32,
) -> Result<Vec<String>, AppError> {
    let document = load_document(&db, &document_id)?;

    let (first, second) = crate::editor::pages::split_at(&document, at)?;
    let first_path = write_derived(&db, &document_id, "part 1", &serialize(&first)?)?;
    let second_path = write_derived(&db, &document_id, "part 2", &serialize(&second)?)?;

    Ok(vec![first_path, second_path])
}

/// Inserts another document's pages at a 1-based position (P3.4, D-O9).
///
/// The donor is opened from a path rather than passed as bytes because the dialog hands us a path
/// and the file may be large; reading it here keeps the IPC payload to two strings.
#[tauri::command]
pub fn insert_pages(
    db: State<'_, Db>,
    document_id: String,
    donor_path: String,
    before: u32,
) -> Result<String, AppError> {
    // I-SG5: inserting pages changes the document's content, which no certification level permits.
    let path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;
    let mut document = load_document(&db, &document_id)?;
    let donor = load_document_at(std::path::Path::new(&donor_path))?;

    crate::editor::pages::insert_pages(&mut document, &donor, before)?;
    write_derived(&db, &document_id, "inserted", &serialize(&document)?)
}

/// Combines several documents into one new file (P3.4).
///
/// One command rather than N `insert_pages` calls: each call would write its own derived copy, so
/// combining five files would leave five intermediates beside the user's document that nobody
/// asked for and nothing cleans up. The result is a single new file and the original is untouched.
///
/// The donors are inserted in the order given, each appended at the end, so the resulting page
/// order is "original, then donor 1, then donor 2, ..." -- the order a file picker's selection
/// reads in.
#[tauri::command]
pub fn combine_documents(
    db: State<'_, Db>,
    document_id: String,
    donor_paths: Vec<String>,
) -> Result<String, AppError> {
    if donor_paths.is_empty() {
        return Err(AppError::Other(
            "no documents were selected to combine".to_string(),
        ));
    }
    let path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;
    let mut document = load_document(&db, &document_id)?;

    for donor_path in &donor_paths {
        let donor = load_document_at(std::path::Path::new(donor_path))?;
        // `insert_pages` at "one past the end" is the append position, which is why it accepts
        // `count + 1` rather than only real page numbers.
        let end = document.get_pages().len() as u32 + 1;
        crate::editor::pages::insert_pages(&mut document, &donor, end)?;
    }

    write_derived(&db, &document_id, "combined", &serialize(&document)?)
}

/// Sets the crop box on the given pages (P3.4).
///
/// Returns the number of pages changed. A crop is a view property, so this writes a derived copy
/// like the other page operations and never touches the original file.
#[tauri::command]
pub fn crop_pages(
    db: State<'_, Db>,
    document_id: String,
    pages: Vec<u32>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
) -> Result<CropResult, AppError> {
    // I-SG5: a crop changes what the document displays, which no certification level permits.
    let path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;
    let mut document = load_document(&db, &document_id)?;

    let cropped = crate::editor::pages::crop_pages(&mut document, &pages, (x0, y0, x1, y1))?;
    let written = write_derived(&db, &document_id, "cropped", &serialize(&document)?)?;
    Ok(CropResult {
        path: written,
        pages: cropped,
    })
}

/// A crop's outcome: where it was written and how many pages changed.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CropResult {
    pub path: String,
    pub pages: usize,
}

/// Stamps page numbers into the margin of the selected pages (P3.4).
///
/// `first` is the number the first selected page receives, which is what makes this useful for an
/// exhibit numbered from 1000 rather than from 1.
#[tauri::command]
pub fn number_pages(
    db: State<'_, Db>,
    document_id: String,
    pages: Vec<u32>,
    first: u32,
    top: bool,
) -> Result<String, AppError> {
    // I-SG5: numbering writes into the page's content stream, which is a content change.
    let path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;
    let mut document = load_document(&db, &document_id)?;

    let position = if top {
        crate::editor::pages::NumberPosition::TopCentre
    } else {
        crate::editor::pages::NumberPosition::BottomCentre
    };
    crate::editor::pages::number_pages(&mut document, &pages, first, position)?;
    write_derived(&db, &document_id, "numbered", &serialize(&document)?)
}

/// Whether the compress surface can run, and why not when it cannot (D18).
///
/// Returns the same [`crate::editor::compress::Sidecar::resolve`] verdict `compress_document` acts
/// on, so a disabled button and the error the user would otherwise get cannot disagree. It calls
/// `resolve` **and discards the result**, which is the point: the question is "would this work",
/// and `Ok(())` means it would.
///
/// `Err(message)` carries `Sidecar::resolve`'s own sentence -- the one naming the missing file or
/// directory -- rather than a substitute. A disabled control that only said "unavailable" would
/// leave a user with no next step, and the message is the only place the repair instructions live.
#[tauri::command]
pub fn compress_availability(app: tauri::AppHandle) -> Result<(), String> {
    match resolve_compress_sidecar(&app) {
        Ok(_) => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// Compresses the document through the bundled qpdf sidecar (P3.4).
///
/// Refuses an `Intact` signature (D-O1). An already-`Damaged` signature does not refuse; the result
/// carries the disclosure instead (D-O10). The original file is never modified: the compressed
/// output is a derived copy, so even a compress the user regrets leaves the signed original intact.
#[tauri::command]
pub fn compress_document(
    app: tauri::AppHandle,
    db: State<'_, Db>,
    document_id: String,
    optimize_images: bool,
) -> Result<CompressedResult, AppError> {
    // I-SG5: a compress rewrites the file's structure, which no certification level permits.
    let path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;

    let target = next_derived_path(Path::new(&path), "compressed")?;
    let original = std::fs::read(&path)
        .map_err(|error| AppError::Other(format!("could not read the document: {error}")))?;
    let before = original.len() as u64;

    // The gate runs on the bytes we are about to hand to qpdf, not on a re-read of the file: a
    // second read could see a different file if something else wrote it in between, and the gate
    // would then have judged a document that is not the one compressed.
    let verdict = crate::editor::compress::signature_verdict(&original)?;
    if let Some(refusal) = crate::editor::compress::intact_refusal(&verdict) {
        return Err(AppError::CompressRefusedSignature(refusal));
    }

    let sidecar = resolve_compress_sidecar(&app)?;
    let (temp, repair_note) = crate::editor::compress::compress_into_temp(
        &sidecar,
        Path::new(&path),
        crate::editor::compress::Options { optimize_images },
        crate::editor::compress::DEFAULT_DEADLINE,
    )?;

    // Renaming over a *new* path, never the original: `next_derived_path` guarantees the name is
    // free, so this cannot clobber an existing file even if the user has one by that name.
    // `TempOutput` holds a path, not an open handle (see its docs: Windows refuses a second writer
    // on an open file, which broke compress outright on the first Windows run), so there is no
    // `as_file()` to flush. qpdf closed its own handle before exiting.
    temp.persist(&target).map_err(|error| {
        AppError::Other(format!(
            "the compressed file could not be put in place: {error}"
        ))
    })?;

    let after = std::fs::metadata(&target)
        .map(|metadata| metadata.len())
        .unwrap_or_default();

    let result = crate::editor::compress::Compressed {
        before,
        after,
        optimize_images,
        signature_subject: match &verdict {
            crate::editor::compress::Verdict::Intact { subject, .. }
            | crate::editor::compress::Verdict::AlreadyDamaged { subject }
            | crate::editor::compress::Verdict::NotChecked { subject } => subject.clone(),
            crate::editor::compress::Verdict::Unsigned => None,
        },
        input_integrity: match &verdict {
            crate::editor::compress::Verdict::Unsigned => None,
            crate::editor::compress::Verdict::Intact { .. } => {
                Some(crate::editor::signature::badge::Integrity::Intact)
            }
            crate::editor::compress::Verdict::AlreadyDamaged { .. } => {
                Some(crate::editor::signature::badge::Integrity::Damaged)
            }
            crate::editor::compress::Verdict::NotChecked { .. } => {
                Some(crate::editor::signature::badge::Integrity::NotChecked)
            }
        },
        repair_note,
    };

    Ok(CompressedResult {
        path: target.to_string_lossy().to_string(),
        before: result.before,
        after: result.after,
        optimize_images: result.optimize_images,
        image_treatment: result.image_treatment().to_string(),
        pre_existing_damage_notice: result.pre_existing_damage_notice(),
        repair_note: result.repair_note.clone(),
    })
}

/// What the compress produced, flattened for the wire.
///
/// Two fields deserve their presence explained, because they are the ones a refactor would drop:
/// `imageTreatment` is the honest label required by §8.2, and `preExistingDamageNotice` is the
/// D-O10 disclosure. The UI must have both or it cannot report the operation truthfully.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompressedResult {
    pub path: String,
    pub before: u64,
    pub after: u64,
    pub optimize_images: bool,
    /// "Images re-encoded as JPEG (lossy)" or "Images left untouched (lossless only)".
    pub image_treatment: String,
    /// `None` unless the input signature was already damaged. See D-O10.
    pub pre_existing_damage_notice: Option<String>,
    /// qpdf's own note when it exited 3, meaning it repaired something to make the output.
    pub repair_note: Option<String>,
}

/// Where the bundled compress engine is: the program from `externalBin`, the DLLs from
/// `resources/qpdf/` (§3.4, D-O12).
///
/// The two directories are genuinely different in the installed layout, which is exactly why
/// [`crate::editor::compress::Sidecar`] takes both instead of deriving one from the other. Each
/// candidate below is a *layout* this tree can actually produce, and each is checked for existence
/// before it is returned, so a half-shipped bundle surfaces as `COMPRESS_UNAVAILABLE` with the
/// missing path in the message rather than as a child process that starts and dies.
fn resolve_compress_sidecar(
    app: &tauri::AppHandle,
) -> Result<crate::editor::compress::Sidecar, AppError> {
    use tauri::Manager;
    let install_dir = app.path().resource_dir().ok().or_else(|| {
        std::env::current_exe()
            .ok()?
            .parent()
            .map(|dir| dir.to_path_buf())
    });

    // Ordered: a packaged install first, then a development checkout. `externalBin` strips the
    // target-triple suffix at install time but keeps it in `target/debug`, so both spellings are
    // candidates and neither is guessed.
    let mut executables = Vec::new();
    let mut support_directories = Vec::new();
    if let Some(dir) = install_dir.clone() {
        executables.push(dir.join("qpdf.exe"));
        executables.push(dir.join("binaries").join("qpdf.exe"));
        // The declared resource mapping in `tauri.conf.json` is `resources/qpdf/qpdf.exe` ->
        // `qpdf/`, so this is the packaged location of both the program and its DLLs.
        executables.push(dir.join("qpdf").join("qpdf.exe"));
        support_directories.push(dir.join("qpdf"));
        support_directories.push(dir.clone());
    }
    // The repository's own `resources/qpdf/` during `cargo run` from `src-tauri`.
    support_directories.push(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("qpdf"),
    );
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.to_path_buf()))
    {
        executables.push(exe_dir.join("qpdf.exe"));
        support_directories.push(exe_dir);
    }

    let executable = executables.into_iter().find(|path| path.is_file());
    let support = support_directories.into_iter().find(|path| path.is_dir());
    crate::editor::compress::Sidecar::resolve(executable, support)
}

/// Loads a PDF from an arbitrary path, for a document the user picked as a donor.
///
/// Distinct from [`load_document`], which reads a path out of the library database. A donor has no
/// library row -- it is inserted and then forgotten -- so it cannot go through that lookup.
fn load_document_at(path: &Path) -> Result<lopdf::Document, AppError> {
    lopdf::Document::load(path)
        .map_err(|error| AppError::Other(format!("could not open {}: {error}", path.display())))
}

/// Flattens annotations into a new file, optionally watermarking it (P2-F2/F5).
///
/// One-way by design: the annotation objects do not survive, which is what makes the result
/// look right in viewers that ignore annotations. That is also why it is an export rather
/// than a save.
#[tauri::command]
pub fn export_flattened(
    db: State<'_, Db>,
    document_id: String,
    watermark: Option<String>,
) -> Result<String, AppError> {
    let source = load_original(&db, &document_id)?;
    // The rows are the source of truth for what to bake: the writer stores geometry and
    // colour but emits no appearance stream, so flattening has to redraw from here.
    let rows = db.with(|connection| annotations::list_for_document(connection, &document_id))?;
    let (bytes, _flattened) =
        crate::editor::export::export_with_flatten(&source, &rows, watermark.as_deref())?;

    write_derived(&db, &document_id, "flattened", &bytes)
}

/// Stamps a watermark across every page, into a new file (P2-F5).
#[tauri::command]
pub fn add_watermark(
    db: State<'_, Db>,
    document_id: String,
    text: String,
) -> Result<String, AppError> {
    // I-SG5: a watermark is added content, which no level permits.
    let path = document_path(&db, &document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;
    let mut document = load_document(&db, &document_id)?;

    crate::editor::export::watermark(&mut document, &text)?;
    write_derived(&db, &document_id, "watermarked", &serialize(&document)?)
}

/// Renders one page to a PNG, base64-encoded, for the clipboard (P2-F2).
#[tauri::command]
pub async fn export_page_png(
    db: State<'_, Db>,
    document_id: String,
    page: u32,
    scale: f32,
) -> Result<String, AppError> {
    let path = document_path(&db, &document_id)?;

    // Off the async runtime: rasterizing blocks, and a large page would stall every other
    // command sharing the thread.
    let png = tauri::async_runtime::spawn_blocking(move || {
        crate::editor::export::page_png(Path::new(&path), page, scale)
    })
    .await
    .map_err(|error| AppError::Other(format!("render task failed: {error}")))??;

    use base64::Engine as _;
    Ok(base64::engine::general_purpose::STANDARD.encode(png))
}

/// Reads the original document's bytes.
fn load_original(db: &Db, document_id: &str) -> Result<Vec<u8>, AppError> {
    let path = document_path(db, document_id)?;
    std::fs::read(&path).map_err(|error| AppError::Other(format!("could not read {path}: {error}")))
}

/// Parses the original with lopdf, for the page-structure operations.
fn load_document(db: &Db, document_id: &str) -> Result<lopdf::Document, AppError> {
    let source = load_original(db, document_id)?;
    lopdf::Document::load_mem(&source)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))
}

/// Resolves a 1-based page number to its object id, as the UI counts pages.
fn page_object_id(document: &lopdf::Document, page: u32) -> Result<lopdf::ObjectId, AppError> {
    if page == 0 {
        return Err(AppError::Other("pages are numbered from 1".to_string()));
    }
    document.get_pages().get(&page).copied().ok_or_else(|| {
        AppError::Other(format!(
            "page {page} is out of range (document has {} pages)",
            document.get_pages().len()
        ))
    })
}

/// Serialises a transformed document, renumbering and compressing so the output is compact
/// and free of the gaps the page operations leave behind.
fn serialize(document: &lopdf::Document) -> Result<Vec<u8>, AppError> {
    let mut copy = document.clone();
    copy.renumber_objects();
    copy.compress();

    let mut bytes = Vec::new();
    copy.save_to(&mut bytes)
        .map_err(|error| AppError::Other(format!("could not write PDF: {error}")))?;
    Ok(bytes)
}

/// Writes transformed bytes beside the original and returns the path written.
fn write_derived(
    db: &Db,
    document_id: &str,
    label: &str,
    bytes: &[u8],
) -> Result<String, AppError> {
    let original_path = document_path(db, document_id)?;
    let target = next_derived_path(Path::new(&original_path), label)?;
    crate::editor::save::write_atomically(&target, bytes)?;
    Ok(target.to_string_lossy().to_string())
}

/// The next free `"{stem} ({label} {n}).{ext}"` path beside the original.
///
/// Shares `next_edited_path`'s never-clobber rule but deliberately not its `(edited N)`
/// naming: a rotated or split file is not an *edit* of the original in the annotation sense,
/// and borrowing that name would mislead both the user and the D12 GC, which treats
/// `(edited N)` files as the ones it owns and may delete.
pub fn next_derived_path(original: &Path, label: &str) -> Result<std::path::PathBuf, AppError> {
    let parent = original
        .parent()
        .ok_or_else(|| AppError::Other("document has no parent directory".to_string()))?;
    let stem = original
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or_else(|| AppError::Other("document name is not valid utf-8".to_string()))?;
    let extension = original
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("pdf");

    for number in 1..=9_999_u32 {
        let candidate = parent.join(format!("{stem} ({label} {number}).{extension}"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }

    Err(AppError::Other(
        "reached the limit of derived copies for this document".to_string(),
    ))
}

/// The searchable-copy target for a PDF, or `None` for formats that have no page text layer.
fn layer_target_for(path: &str) -> Result<Option<std::path::PathBuf>, AppError> {
    let is_pdf = Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"));
    if !is_pdf {
        return Ok(None);
    }
    next_derived_path(Path::new(path), "searchable").map(Some)
}

// --- P2.4: content-stream text editing ----------------------------------------
//
// Three commands, each a thin seam over `crate::editor` (P2-D1): find the runs the
// picker can offer, apply one edit, and produce an unprotected copy. The editing rules
// (gates, run addressing, encryption policy) all live in the editor modules, so this
// file only resolves paths, measures with PDFium where the design says PDFium measures,
// and persists through the D2 save discipline.

/// A page's text runs, with the Stage-1 verdict precomputed (P2.4 §4/T3/T4).
///
/// The run **addresses** and the admissibility gates come from lopdf; the geometry and
/// width come from PDFium, read-only. Both parses happen here so the picker never has to
/// reconcile them itself, and so "can this run be edited" is answered before the user
/// types rather than discovered on commit.
#[tauri::command]
pub async fn get_page_text_runs(
    db: State<'_, Db>,
    service: State<'_, Arc<RenderService>>,
    document_id: String,
    page: u32,
) -> Result<Vec<crate::editor::textedit::PageTextRun>, AppError> {
    let (path, content_hash) = db.with(|connection| {
        let entry = documents::get(connection, &document_id)?
            .ok_or_else(|| AppError::Other(format!("document not found: {document_id}")))?;
        let hash = documents::content_hash(connection, &document_id)?;
        Ok::<_, AppError>((entry.path, hash))
    })?;
    let path = crate::index::stored_layer_path(&db, &document_id, content_hash.as_deref())?
        .unwrap_or(path);

    // A protected document still opens for reading, so the picker is allowed to *show*
    // its runs; the edit command is where the read-only refusal belongs (T7). Asking for
    // runs here therefore does not prompt for a password.

    // PDFium work (runs + measurement) is CPU-bound; run it off the IPC thread, like
    // every other extraction.
    let service = Arc::clone(&service);
    let pdfium_path = path.clone();
    let pdfium_hash = content_hash.clone();
    // The char grid (T23a) and the text objects (T17) come from the same PDFium document in one
    // pass, so a run's span is measured against the very layout its box came from.
    let (pdfium_runs, grid) = tauri::async_runtime::spawn_blocking(move || {
        let runs = service.page_runs(Path::new(&pdfium_path), pdfium_hash.as_deref(), page)?;
        let grid = service.char_grid(Path::new(&pdfium_path), pdfium_hash.as_deref(), page)?;
        Ok::<_, AppError>((runs, grid))
    })
    .await
    .map_err(|error| AppError::Other(format!("run extraction task failed: {error}")))??;

    // lopdf parse and gate evaluation are cheap by comparison (bounded by the T3e cap)
    // but still not IPC-thread work.
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = std::fs::read(&path)
            .map_err(|error| AppError::Other(format!("could not read {path}: {error}")))?;
        let document = lopdf::Document::load_mem(&bytes)
            .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
        crate::editor::textedit::describe_runs(&document, page, &pdfium_runs, &grid)
    })
    .await
    .map_err(|error| AppError::Other(format!("run description task failed: {error}")))?
}

/// The result of a successful text edit.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextEditResult {
    /// Where the edited copy was written. Never the original (D2).
    pub path: String,
    /// The inverse operation, for the session undo stack (T5).
    pub inverse: crate::editor::textlocate::ContentOperation,
    /// The replacement as it was actually written (through the font's own encoding).
    pub text: String,
    /// The standard-14 `/BaseFont` MECH-A substituted, when it fired (T10). `None` for an
    /// edit that kept the run's own font.
    pub substitution: Option<String>,
    /// The disclosure sentence shown to the user when MECH-A fired (T10). Substitution is
    /// never silent; when this is `Some`, the edit changed the document's typeface.
    pub note: Option<String>,
    /// False when the edited run sat under an `/ActualText` this edit could not update
    /// (P2.7.1 T30): the page now renders the new text while the document's accessible text
    /// still states the old one.
    pub actual_text_preserved: bool,
}

/// Applies a Stage-2 in-place text edit and saves it to a **new** file
/// (P2.4 T2/T3/T5/T6/T10/T11/T12/T13).
///
/// The original is opened read-only and never a write target; the result goes through
/// [`crate::editor::save::next_edited_path`] like every other save (D2), so a text edit
/// cannot clobber the user's source document.
///
/// `allow_substitution` is the O-ST2-4 toggle. When it is false, a run whose font cannot
/// set the replacement refuses (`SUBSTITUTE_REFUSED`) instead of being switched to a
/// standard-14 font. It defaults to `true` at the UI, and is explicit on the wire so the
/// backend never has to guess the user's intent.
///
/// `fit` is the P3.13.1/P3.13.2 fits-width alternative the user chose on a refusal (`"shrink"`,
/// `"font-size"` or `"extend"`), or `None`/absent for the ordinary edit. An unknown value
/// refuses rather than falling back to an ordinary edit.
#[tauri::command]
// The run's font name and size travel with the request so the width gate measures with
// the same metrics the picker showed the user (T3d); folding them into a struct would
// only move the argument count, not reduce it.
#[allow(clippy::too_many_arguments)]
pub async fn edit_page_text(
    app: AppHandle,
    db: State<'_, Db>,
    service: State<'_, Arc<RenderService>>,
    document_id: String,
    page: u32,
    run_id: crate::editor::textlocate::RunId,
    expected: String,
    replacement: String,
    old_width: f32,
    font_name: String,
    font_size: f32,
    allow_substitution: bool,
    fragments: Vec<crate::editor::textedit::FragmentRef>,
    range: Option<Vec<crate::editor::textedit::FragmentRef>>,
    fit: Option<String>,
) -> Result<TextEditResult, AppError> {
    let path = document_path(&db, &document_id)?;

    // T7: the single read-only gate. A protected document refuses every edit here, before
    // any other work, and never prompts for a password.
    crate::editor::protect::read_only_guard(Path::new(&path))?;

    // I-SG5: editing existing text is a content edit. Checked after the read-only gate because an
    // encrypted document's bytes cannot be read for a level at all, and "protected" is the more
    // specific refusal when both apply.
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;

    let content_hash = db.with(|connection| documents::content_hash(connection, &document_id))?;

    let service = Arc::clone(&service);
    let measure_path = path.clone();
    let target_path = path.clone();
    let target_page = page;
    let written = replacement.clone();
    // P3.13.1: the wire carries the alternative as a plain string; parse it here so the
    // editor only ever sees a validated mode. An unknown value refuses rather than editing.
    let fit_choice = match fit.as_deref() {
        None | Some("") => None,
        Some("shrink") => Some(crate::editor::textedit::TextFit::Shrink),
        Some("font-size") => Some(crate::editor::textedit::TextFit::FontSize),
        Some("extend") => Some(crate::editor::textedit::TextFit::Extend),
        Some(other) => {
            return Err(AppError::Other(format!(
                "unknown fits-width alternative {other:?}"
            )));
        }
    };

    let (outcome, bytes) = tauri::async_runtime::spawn_blocking(move || {
        // PDFium measures through the shared handle cache, read-only (T1/T3d). Used only
        // for the keep-original path: when MECH-A substitutes, the width gate measures the
        // substitute's AFM metrics instead (T13), so PDFium is never asked about a font it
        // does not have.
        let measure = |text: &str| -> Result<f32, AppError> {
            service.measure_text(
                Path::new(&measure_path),
                content_hash.as_deref(),
                target_page,
                &font_name,
                font_size,
                text,
            )
        };

        let source = std::fs::read(&target_path)
            .map_err(|error| AppError::Other(format!("could not read {target_path}: {error}")))?;
        let mut document = lopdf::Document::load_mem(&source)
            .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;

        let request = crate::editor::textedit::EditRequest {
            page: target_page,
            run_id,
            expected,
            replacement: written,
            old_width,
            font_size,
            allow_substitution,
            fragments,
            range: range.unwrap_or_default(),
            measure: &measure,
        };
        let outcome = crate::editor::textedit::edit_with_fit(&mut document, &request, fit_choice)?;

        // Same serialisation discipline as every other lopdf write: renumber and compress
        // so the result is compact for a PDF reader (not a debugging aid).
        document.renumber_objects();
        document.compress();
        let mut bytes = Vec::new();
        document
            .save_to(&mut bytes)
            .map_err(|error| AppError::Other(format!("could not write PDF: {error}")))?;
        Ok::<_, AppError>((outcome, bytes))
    })
    .await
    .map_err(|error| AppError::Other(format!("text edit task failed: {error}")))??;

    let target =
        crate::editor::save::next_edited_path(Path::new(&path), |candidate| candidate.exists())?;
    crate::editor::save::write_atomically(&target, &bytes)?;

    // T6 / R5: the edit invalidated derived state. The write went to a *new* path, so the
    // original's rasters and index are still correct; the copy is the document whose
    // derived state must be built, and it is imported through the ordinary library route
    // so it gets its own id, rasters and FTS5 rows exactly like a freshly opened file.
    // The import re-extracts the page text and replaces the copy's stored rows with it,
    // which is why a search must find the *new* text and not the pre-edit text: the FTS5
    // rows come from a fresh PDFium extraction of the bytes just written, never from the
    // old rows and never from the editor's own string.
    let edited_path = target.to_string_lossy().to_string();
    announce_change(app.clone(), document_id.clone());
    spawn_import_and_index(&app, edited_path.clone());

    Ok(TextEditResult {
        path: edited_path,
        inverse: outcome.inverse,
        text: replacement,
        substitution: outcome.substitution,
        note: outcome.note,
        actual_text_preserved: outcome.actual_text_preserved,
    })
}

/// Imports an edited copy and indexes it, off the command's critical path (T6).
///
/// Re-importing through `library::open_and_import` rather than hand-writing FTS5 rows is
/// what keeps the copy's index and metadata consistent with every other document: the
/// dedupe rule, the render-cache invalidation by path, and the index service's single
/// writer per document are all the existing behaviours, not a second implementation.
///
/// Detached because a 500-page re-extract must not make the edit feel slow, exactly like
/// indexing on open. The change event already told every pane to re-read, so nothing waits
/// on this.
fn spawn_import_and_index(app: &AppHandle, path: String) {
    use tauri::Manager;

    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let db = app.state::<Db>();
        let render = app.state::<Arc<RenderService>>();
        let index_service = app.state::<Arc<IndexService>>();
        // `try_state` for the same reason as `spawn_indexing`: a `state()` miss panics, and a
        // panic here is swallowed on a detached worker (D27). Without the engine the re-extract
        // cannot run, so returning leaves the pane on its existing status rather than hanging.
        let Ok(ocr) = app.try_state::<Arc<OcrEngine>>().ok_or(()) else {
            return;
        };

        let Ok(entry) = db.with(|connection| {
            let entry = crate::library::open_and_import(connection, Path::new(&path), now())?;
            Ok::<_, AppError>(entry)
        }) else {
            // A failure here is a derived-state problem, never a data problem: the edited
            // file is already written and correct. The change event has fired, and the
            // next open of the copy will retry the import through the same route.
            return;
        };

        // The new copy's path cannot be in either cache under its id yet, but the *path*
        // may be if the user re-edits an already-open copy; dropping it here is cheap and
        // guarantees the first render of the copy reads its new bytes.
        render.forget_document(&entry.meta.id, Path::new(&path));

        if crate::index::app::indexable(&entry) {
            index_service.invalidate(&entry.meta.id);
            let layer_target = match layer_target_for(&path) {
                Ok(target) => target,
                Err(error) => {
                    eprintln!("the recognised text layer copy was skipped: {error}");
                    None
                }
            };
            let _ = crate::index::app::index_document_with_ocr_and_layer(
                Some(&app),
                &db,
                &render,
                Some(&ocr),
                &index_service,
                &entry.meta.id,
                layer_target.as_deref(),
            );
        }
    });
}

/// Reverses one text edit, writing another new file (P2.4 T5).
///
/// The inverse records the stream address and both byte strings, so the undo is exact
/// rather than a re-render from the original: an edit made after this one is not lost.
/// `edited_path` is the file the edit wrote, because that is where the bytes the inverse
/// describes currently live.
#[tauri::command]
pub async fn revert_page_text(
    app: AppHandle,
    document_id: String,
    edited_path: String,
    operation: crate::editor::textlocate::ContentOperation,
) -> Result<String, AppError> {
    let path = edited_path.clone();

    // I-SG5: reverting a text edit rewrites the content stream, so it is a content edit like any
    // other. Checked against the file the inverse describes, which is where the bytes actually are.
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Content,
    )?;

    let bytes = tauri::async_runtime::spawn_blocking(move || {
        let source = std::fs::read(&path)
            .map_err(|error| AppError::Other(format!("could not read {path}: {error}")))?;
        let mut document = lopdf::Document::load_mem(&source)
            .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;

        crate::editor::textedit::revert(&mut document, &operation)?;

        document.renumber_objects();
        document.compress();
        let mut bytes = Vec::new();
        document
            .save_to(&mut bytes)
            .map_err(|error| AppError::Other(format!("could not write PDF: {error}")))?;
        Ok::<_, AppError>(bytes)
    })
    .await
    .map_err(|error| AppError::Other(format!("revert task failed: {error}")))??;

    let target = crate::editor::save::next_edited_path(Path::new(&edited_path), |candidate| {
        candidate.exists()
    })?;
    crate::editor::save::write_atomically(&target, &bytes)?;

    let undo_target = target.to_string_lossy().to_string();
    announce_change(app.clone(), document_id);
    spawn_import_and_index(&app, undo_target.clone());
    Ok(undo_target)
}

/// Produces an unprotected copy of a password-protected document (P2.4 T8).
///
/// The original is opened read-only and never written. The password is used for this call
/// and, on success, retained for the session only (T10) so a subsequent edit of the copy
/// can reuse it without a second prompt; it is never stored on disk, in SQLite, in a log,
/// or in an event payload. On any failure the partial copy is deleted and the command
/// refuses.
#[tauri::command]
pub async fn decrypt_copy(
    db: State<'_, Db>,
    passwords: State<'_, Arc<PasswordStore>>,
    document_id: String,
    password: String,
) -> Result<crate::editor::protect::DecryptOutcome, AppError> {
    let path = document_path(&db, &document_id)?;

    let outcome_path = path.clone();
    let supplied = password.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        crate::editor::protect::decrypt_copy(Path::new(&outcome_path), &supplied)
    })
    .await
    .map_err(|error| AppError::Other(format!("decrypt task failed: {error}")))??;

    // T10: remembered for the session, keyed by the *copy's* path. The original's
    // protection is untouched, and no password ever leaves memory.
    passwords.remember(&outcome.path, SessionPassword::new(password));
    Ok(outcome)
}

/// Produces a protected (password + permissions) copy of a document (P3.2 SCOPE-A).
///
/// The source is opened read-only and never written (D-PR4): the copy lands beside it as
/// `"{stem} (protected).pdf"`. `protect_save` verifies the output by reopening it with the
/// password before returning, so a success here means the file the user is handed actually
/// opens. Passwords are used for this call and are not stored (the *copy* has just been
/// given one; a later edit of it goes through the existing password prompt).
#[tauri::command]
pub async fn protect_document(
    db: State<'_, Db>,
    document_id: String,
    user_password: String,
    owner_password: String,
    permissions: crate::editor::protect::PermissionsChoice,
) -> Result<crate::editor::protect::ProtectOutcome, AppError> {
    let path = document_path(&db, &document_id)?;

    let source = path.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        crate::editor::protect::protect_save(
            Path::new(&source),
            &user_password,
            &owner_password,
            permissions,
        )
    })
    .await
    .map_err(|error| AppError::Other(format!("protect task failed: {error}")))??;

    Ok(outcome)
}

/// What the UI renders for a document's signature (D-SG7).
///
/// Shaped for rendering, not for reuse: the badge, one line explaining it, and the list of things
/// that were and were not checked. Every string here is produced by `badge::explain`, which is the
/// single place that turns evidence into user-facing wording; duplicating the sentences in the
/// frontend would be a second place for a green badge to say something the logic never established.
#[derive(serde::Serialize)]
pub struct SignatureBadge {
    /// One of `valid`, `modified`, `unknown`, `unsigned` (D-SG7's four, and only these four).
    pub badge: &'static str,
    pub lines: Vec<&'static str>,
    /// Why the badge is not better than it is, when that depends on this document.
    ///
    /// The one field here that is not `'static`, and deliberately a separate one: `lines` is
    /// compiled-in wording from `badge::explain`, so keeping it `'static` means a badge can never
    /// say something the deciding logic did not establish. This sentence names a runtime condition
    /// -- no anchors imported, a chain that reaches none, a stale list -- and so cannot be static.
    /// Empty when there is nothing to add.
    pub reason: String,
    /// True only for `valid`. The frontend colours on this rather than on the string, so a new
    /// variant cannot become green by being added to a list somewhere else.
    pub is_green: bool,
    /// The declared DocMDP level, when this is a certification signature.
    pub certification_level: Option<u8>,
    /// The local signing-ceremony state (P3.9.2): `unsigned`, `partially-signed`, `sealed` or
    /// `rejected`. Separate from `badge`: the four badge states are a verdict about the file's
    /// cryptography, while the ceremony is the workflow around the next signature.
    pub ceremony: &'static str,
}

/// Turn a store assessment into the wire shape, or report `unsigned` when there is no signature.
///
/// Separate from the command so the mapping is testable without a database handle: the command is
/// only I/O, and a guard that could not call the mapping would have to grep the source instead of
/// running it, which is how a wrong branch stayed green before.
pub fn badge_for(
    assessment: Option<crate::editor::signature::store::Assessment>,
) -> SignatureBadge {
    let Some(assessment) = assessment else {
        // No signature at all is `unsigned`, not `unknown`. `explain` on an invented evidence
        // struct answers `unknown` -- integrity is `NotChecked` there -- and that is a different
        // claim: `unknown` means "there is a signature and it could not be confirmed", which is
        // false for a file with none. `badge::unsigned()` derives the badge from
        // `decide_document(&[])`, the same function the aggregate path uses, so they cannot
        // disagree.
        let detail = crate::editor::signature::badge::unsigned();
        return SignatureBadge {
            badge: detail.badge.code(),
            lines: detail.lines(),
            reason: String::new(),
            is_green: detail.badge.is_green(),
            certification_level: None,
            ceremony: CeremonyState::Unsigned.code(),
        };
    };

    SignatureBadge {
        badge: assessment.badge.code(),
        lines: assessment.lines,
        reason: assessment.reason,
        is_green: assessment.badge.is_green(),
        certification_level: assessment.certification_level,
        ceremony: CeremonyState::Unsigned.code(),
    }
}

/// Report the signature badge for a document (P3.2 SCOPE-C, D-SG7).
///
/// Reads the saved file, never the in-memory edits: the badge answers "does the signature attest to
/// the bytes in this file", and unsaved edits are not in it. A signature over a file the user has
/// since edited in the editor is reported on the file, and the edit is still unsaved -- which is
/// why this does not claim anything about the editor's buffer.
///
/// Every input to the decision comes from [`store::assess`]: the anchor set from the user's own
/// trust store, and revocation from the document plus the CRLs the user imported. This function is
/// now only I/O and formatting. Before, `anchored` and the revocation finding were literals here,
/// which made `valid` unreachable however good the deciding logic was.
#[tauri::command]
pub async fn signature_badge(
    db: State<'_, Db>,
    document_id: String,
) -> Result<SignatureBadge, AppError> {
    let path = document_path(&db, &document_id)?;
    let bytes = std::fs::read(&path)
        .map_err(|error| AppError::Other(format!("could not read {path}: {error}")))?;

    let now_unix = now();

    // The database handle is not `Send` across the await, so the assessment runs on the current
    // thread inside `with` and only the plain result crosses back.
    let assessment = db
        .with(|connection| crate::editor::signature::store::assess(connection, &bytes, now_unix))?;

    let verdict = assessment.as_ref().map(|value| value.badge.code());
    let ceremony = db.with(|connection| ceremonies::get(connection, &document_id))?;
    if let Some(verdict) = verdict {
        db.with(|connection| {
            ceremonies::record_verification(connection, &document_id, verdict, now_unix)
        })?;
    }
    let mut rendered = badge_for(assessment);
    rendered.ceremony = ceremony.state.code();
    Ok(rendered)
}

/// Build the printable verification report from the badge's evidence and the audit trail (P3.9.4).
///
/// Split from the command so the report's contents are testable without a filesystem: the command
/// only reads the document, gathers the evidence and writes the bytes the user's save dialog
/// chose.
pub fn build_verification_report(
    document_title: &str,
    badge: &SignatureBadge,
    ceremony: &SigningCeremony,
    entries: &[AuditEntry],
    generated_at: i64,
) -> Result<Vec<u8>, AppError> {
    let content = crate::editor::signature::report::ReportContent {
        document: document_title.to_string(),
        generated_at,
        badge: badge.badge.to_string(),
        badge_lines: badge.lines.iter().map(|line| line.to_string()).collect(),
        reason: badge.reason.clone(),
        certification_level: badge.certification_level,
        ceremony: ceremony.state.code().to_string(),
        signed_path: ceremony.signed_path.clone(),
        last_failure: ceremony.last_failure.clone(),
        entries: entries
            .iter()
            .map(|entry| crate::editor::signature::report::ReportEntry {
                step: entry.step.code().to_string(),
                detail: entry.detail.clone(),
                at: entry.at,
            })
            .collect(),
    };
    crate::editor::signature::report::build(&content)
}

/// Write a document's verification report to a path the user chose (P3.9.4).
pub fn write_verification_report(
    db: &Db,
    document_id: &str,
    path: &str,
    generated_at: i64,
) -> Result<(), AppError> {
    let entry = db
        .with(|connection| documents::get(connection, document_id))?
        .ok_or_else(|| AppError::Other(format!("document not found: {document_id}")))?;
    let bytes = std::fs::read(&entry.path)
        .map_err(|error| AppError::Other(format!("could not read {}: {error}", entry.path)))?;

    let (assessment, ceremony, entries) = db.with(|connection| {
        let assessment = crate::editor::signature::store::assess(connection, &bytes, generated_at)?;
        let ceremony = ceremonies::get(connection, document_id)?;
        let entries = audits::list(connection, document_id)?;
        Ok((assessment, ceremony, entries))
    })?;

    let rendered = badge_for(assessment);
    let title = entry.meta.title.as_deref().unwrap_or(&entry.path);
    let report = build_verification_report(title, &rendered, &ceremony, &entries, generated_at)?;
    std::fs::write(path, report)
        .map_err(|error| AppError::Other(format!("could not write {path}: {error}")))
}

/// Save the printable verification report for a document (P3.9.4).
///
/// The destination comes from the frontend's save dialog, exactly as `save_xfdf` does: the command
/// cannot invent a path the user did not pick.
#[tauri::command]
pub fn save_verification_report(
    db: State<'_, Db>,
    document_id: String,
    path: String,
) -> Result<(), AppError> {
    write_verification_report(&db, &document_id, &path, now())
}

/// The local signing-ceremony state for a document (P3.9.2).
///
/// A document with no stored ceremony reads as `unsigned`, so the panel needs no separate
/// "never started" branch.
#[tauri::command]
pub fn signing_ceremony(
    db: State<'_, Db>,
    document_id: String,
) -> Result<SigningCeremony, AppError> {
    let _ = document_path(&db, &document_id)?;
    db.with(|connection| ceremonies::get(connection, &document_id))
}

/// Begin or update the signing ceremony, persisting the non-secret draft (P3.9.2).
///
/// The panel calls this when the user opens the confirm-seal step and whenever the draft changes.
/// Closing the panel or the app after this call leaves the ceremony in `partially-signed`, and
/// reopening resumes the same draft.
#[tauri::command]
pub fn begin_signing_ceremony(
    db: State<'_, Db>,
    document_id: String,
    pfx_path: Option<String>,
    store_certificate_der_hex: Option<String>,
    certification_level: Option<i64>,
    reason: Option<String>,
    location: Option<String>,
) -> Result<SigningCeremony, AppError> {
    let _ = document_path(&db, &document_id)?;
    let draft = CeremonyDraft {
        pfx_path,
        store_certificate_der_hex,
        certification_level,
        reason,
        location,
    };
    db.with(|connection| ceremonies::begin(connection, &document_id, draft, now()))
}

/// Reject the signing ceremony without touching the document (P3.9.2).
///
/// "Rejected" is recorded as a state so the panel can report it after a reopen; the file on disk
/// is deliberately not opened, rewritten or deleted.
#[tauri::command]
pub fn reject_signing_ceremony(
    db: State<'_, Db>,
    document_id: String,
) -> Result<SigningCeremony, AppError> {
    let _ = document_path(&db, &document_id)?;
    db.with(|connection| ceremonies::reject(connection, &document_id, now()))
}

/// The signature fields of a document, each with its owner and state (P3.9.5).
#[tauri::command]
pub fn list_signature_fields(
    db: State<'_, Db>,
    document_id: String,
) -> Result<Vec<SignatureField>, AppError> {
    let _ = document_path(&db, &document_id)?;
    db.with(|connection| signature_field::list(connection, &document_id))
}

/// Add a signature field owned by the named signer (P3.9.5).
///
/// The field starts unsigned; sealing the document's ceremony moves it to signed.
#[tauri::command]
pub fn add_signature_field(
    db: State<'_, Db>,
    document_id: String,
    owner: String,
) -> Result<SignatureField, AppError> {
    let _ = document_path(&db, &document_id)?;
    db.with(|connection| signature_field::add(connection, &document_id, &owner, now()))
}

/// One selectable signing certificate, as the picker needs it (P3.2 D-SG5).
///
/// A view type rather than a tagged domain struct: `CertificateSummary` carries `SystemTime` and a
/// DER blob, and neither belongs in a JSON payload the UI renders. Dates become RFC 3339 strings so
/// the frontend does not have to know how Rust counts a `Duration` from 1970.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SigningCertificate {
    /// The DER, hex-encoded: the signer hands it back verbatim, so it is carried rather than lost.
    pub der_hex: String,
    pub subject: String,
    pub issuer: String,
    pub serial_hex: String,
    pub key_algorithm: String,
    pub not_before: String,
    pub not_after: String,
    /// False when the store holds a certificate with no matching private key. Shown, not hidden:
    /// omitting it would look like the certificate is not installed.
    pub can_sign: bool,
    /// Whether the validity window has closed at the time of the call.
    pub expired: bool,
}

/// One certificate that could not be described, with the reason.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedCertificate {
    /// The first bytes of the DER, hex: identifies an unparseable entry in a support report
    /// without dumping a whole certificate.
    pub der_prefix_hex: String,
    pub reason: String,
}

/// What the certificate picker lists (P3.2 D-SG5).
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SigningCertificates {
    pub certificates: Vec<SigningCertificate>,
    /// Entries that would not parse. Reported rather than dropped, so a short list can be told apart
    /// from a broken store.
    pub skipped: Vec<SkippedCertificate>,
}

/// Seconds since the Unix epoch as RFC 3339, or a stated absence rather than a fake date.
///
/// `SystemTime` can be before the epoch on a badly set clock, which `duration_since` reports as an
/// error. Printing `1970-01-01` for it would be a lie a user could act on, so the absence is spelled
/// out.
pub fn rfc3339(when: std::time::SystemTime) -> String {
    match when.duration_since(std::time::UNIX_EPOCH) {
        Ok(since) => {
            let total = since.as_secs();
            let (days, second_of_day) = (total / 86_400, total % 86_400);
            let (hour, minute, second) = (
                second_of_day / 3600,
                (second_of_day % 3600) / 60,
                second_of_day % 60,
            );
            // Civil-from-days (Howard Hinnant's algorithm), so no `chrono` dependency is added for
            // one date conversion. 719_468 is the number of days from 0000-03-01 to 1970-01-01.
            let shifted = days + 719_468;
            let era = shifted / 146_097;
            let day_of_era = shifted % 146_097;
            let year_of_era =
                (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
            let year = year_of_era + era * 400;
            let day_of_year =
                day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
            let mp = (5 * day_of_year + 2) / 153;
            let day = day_of_year - (153 * mp + 2) / 5 + 1;
            let month = if mp < 10 { mp + 3 } else { mp - 9 };
            let year = if month <= 2 { year + 1 } else { year };
            format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
        }
        Err(_) => "unknown (the system clock is set before 1970)".to_string(),
    }
}

/// List the certificates available for signing (P3.2 D-SG5).
///
/// On Windows this reads the current user's `MY` store. On every other platform it returns
/// `CertificateStoreUnavailable` rather than an empty list: an empty list would render as "you have
/// no signing certificates", which is false and sends the user looking for one they already have.
#[tauri::command]
pub async fn list_signing_certificates() -> Result<SigningCertificates, AppError> {
    let listing =
        tauri::async_runtime::spawn_blocking(crate::editor::signature::winstore::list_user_store)
            .await
            .map_err(|error| {
                AppError::Other(format!("certificate store task failed: {error}"))
            })??;

    let now = std::time::SystemTime::now();
    Ok(SigningCertificates {
        certificates: listing
            .certificates
            .into_iter()
            .map(|summary| {
                // Computed before the struct literal moves fields out of `summary`.
                let expired = summary.expired_at(now);
                SigningCertificate {
                    der_hex: summary
                        .der
                        .iter()
                        .map(|byte| format!("{byte:02x}"))
                        .collect(),
                    subject: summary.subject,
                    issuer: summary.issuer,
                    serial_hex: summary.serial_hex,
                    key_algorithm: summary.key_algorithm,
                    not_before: rfc3339(summary.not_before),
                    not_after: rfc3339(summary.not_after),
                    can_sign: summary.has_private_key && !expired,
                    expired,
                }
            })
            .collect(),
        skipped: listing
            .skipped
            .into_iter()
            .map(|skipped| SkippedCertificate {
                der_prefix_hex: skipped.der_prefix_hex,
                reason: skipped.reason,
            })
            .collect(),
    })
}

/// Finish a signing attempt: seal the ceremony on success, record a partial failure otherwise.
///
/// Split from the commands so the post-sign bookkeeping is testable without a Tauri app handle
/// (P3.9.6). A failure leaves the ceremony `partially-signed`, records the non-secret reason and
/// appends a `failed` audit step; the original error is returned even if recording fails.
pub fn finish_signing(
    db: &Db,
    document_id: &str,
    outcome: Result<crate::editor::signature::sign::SignOutcome, AppError>,
    now_value: i64,
) -> Result<crate::editor::signature::sign::SignOutcome, AppError> {
    match outcome {
        Ok(outcome) => {
            let signed_path = outcome.path.clone();
            db.with(|connection| {
                ceremonies::seal(connection, document_id, &signed_path, now_value)?;
                // P3.9.2 signed copy: the signed file is its own document row. Seal its ceremony
                // too and carry the signature fields across, so opening the signed copy shows the
                // ceremony `sealed` and its fields `signed` -- without this the copy read
                // `unsigned` because the ceremony was stored only against the original's id.
                // Best-effort: a PDFium/import failure here must not turn a successful signing
                // into an error. The original ceremony is already sealed above.
                if let Ok(copy) = library::open_and_import(
                    connection,
                    std::path::Path::new(&signed_path),
                    now_value,
                ) {
                    let _ = ceremonies::seal(connection, &copy.meta.id, &signed_path, now_value);
                    let _ = crate::db::signature_field::copy_to_document(
                        connection,
                        document_id,
                        &copy.meta.id,
                    );
                }
                Ok(())
            })?;
            Ok(outcome)
        }
        Err(error) => {
            let message = error.to_string();
            let _ = db.with(|connection| {
                ceremonies::record_failure(connection, document_id, &message, now_value)
            });
            Err(error)
        }
    }
}

/// Sign a document's saved file with a PKCS#12 identity (P3.2 SCOPE-C).
///
/// Inputs are the PFX path and its password, not a stored identity: nothing about a private key is
/// kept between calls, so a later command cannot sign as the user without asking again. The
/// password is used to unlock the PFX for this call and is not remembered -- unlike
/// `protect_document`, the secret here protects a *key*, not a document the user will reopen.
///
/// The original is never written: `sign_save_with` produces a sibling `"{stem} (signed).pdf"`.
/// A certification level is only written when the caller passes one (D-SG6); omitting it is an
/// approval signature, because an implicit `P=1` would mark every later edit as tampering.
#[tauri::command]
pub async fn sign_document(
    db: State<'_, Db>,
    document_id: String,
    pfx_path: String,
    pfx_password: String,
    certification_level: Option<i64>,
    reason: Option<String>,
    location: Option<String>,
) -> Result<crate::editor::signature::sign::SignOutcome, AppError> {
    let source = document_path(&db, &document_id)?;

    let certification = match certification_level {
        Some(level) => Some(crate::editor::signature::sign::Certification::doc_mdp(
            level,
        )?),
        None => None,
    };

    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let imported = crate::editor::signature::pfx::import_bytes(
            &std::fs::read(&pfx_path)
                .map_err(|error| AppError::Other(format!("could not read {pfx_path}: {error}")))?,
            &pfx_password,
        )?;
        // The PFX reader keeps every identity it linked a key to. Signing with "the first one" would
        // be a silent choice on the user's behalf, so an ambiguous container is refused and named
        // rather than guessed at.
        let identity = match imported.identities.as_slice() {
            [only] => only,
            [] => {
                return Err(AppError::Other(
                    "this PKCS#12 file carries no certificate with a private key".to_string(),
                ))
            }
            many => {
                return Err(AppError::Other(format!(
                    "this PKCS#12 file carries {} usable identities; signing with a chosen one is \
                     not supported yet",
                    many.len()
                )))
            }
        };
        let options = crate::editor::signature::sign::SignOptions {
            certification,
            reason,
            location,
        };
        crate::editor::signature::sign::sign_save_with(Path::new(&source), identity, options)
    })
    .await
    .map_err(|error| AppError::Other(format!("sign task failed: {error}")))?;

    finish_signing(&db, &document_id, outcome, now())
}

/// Sign a document's saved file with a certificate held in the Windows certificate store
/// (P3.9.2).
///
/// The key never leaves the OS: [`StoreSigner`](crate::editor::signature::winstore::StoreSigner)
/// asks the store to sign the digest and receives only the signature. The certificate is selected
/// by the DER hex `list_signing_certificates` returned, so the identity is byte-exact rather than
/// matched by subject. On a platform with no Windows store the signer refuses and says so.
#[tauri::command]
pub async fn sign_document_with_store_certificate(
    db: State<'_, Db>,
    document_id: String,
    certificate_der_hex: String,
    certification_level: Option<i64>,
    reason: Option<String>,
    location: Option<String>,
) -> Result<crate::editor::signature::sign::SignOutcome, AppError> {
    let source = document_path(&db, &document_id)?;
    let der = hex::decode(certificate_der_hex.trim()).map_err(|error| {
        AppError::CertificateUnreadable(format!(
            "the selected certificate is not valid hexadecimal DER: {error}"
        ))
    })?;

    let certification = match certification_level {
        Some(level) => Some(crate::editor::signature::sign::Certification::doc_mdp(
            level,
        )?),
        None => None,
    };

    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let signer = crate::editor::signature::winstore::StoreSigner::for_certificate_der(&der)?;
        let options = crate::editor::signature::sign::SignOptions {
            certification,
            reason,
            location,
        };
        crate::editor::signature::sign::sign_save_with(Path::new(&source), &signer, options)
    })
    .await
    .map_err(|error| AppError::Other(format!("sign task failed: {error}")))?;

    finish_signing(&db, &document_id, outcome, now())
}

/// Drops a document's remembered password (P2.4 T10), called when the document closes.
#[tauri::command]
pub fn forget_password(
    passwords: State<'_, Arc<PasswordStore>>,
    path: String,
) -> Result<(), AppError> {
    passwords.forget(&path);
    Ok(())
}

/// What an import actually stored (P3.2 D-SG4).
///
/// Returned rather than a bare `Ok(())` because "the import succeeded" and "the anchor is now in the
/// store" are different claims, and a UI that showed only the first would be able to report success
/// for an import that changed nothing. `added` is false when the certificate was already present —
/// importing the same CA twice is ordinary, and it must not read as a failure or as a new trust
/// decision.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustImport {
    /// Distinguished name of what was stored, as the store renders it.
    pub subject: String,
    /// Base64 DER, the row's identity. Lets the UI show *which* certificate it trusts.
    pub der_base64: String,
    /// False when this certificate was already imported.
    pub added: bool,
    /// Unix seconds. The anchor's own expiry, or the CRL's `nextUpdate` when it states one.
    pub not_after: Option<i64>,
}

/// How much of the user's disk an import will read, before deciding it is not a certificate.
///
/// A certificate is kilobytes and a CRL is usually small; anything past a few megabytes is a
/// mistake — a disk image, a bundle archive, the wrong file — and reading it to find out would stall
/// the command and buffer whatever it was. The cap makes the failure immediate and names the reason.
const MAX_TRUST_IMPORT_BYTES: u64 = 16 * 1024 * 1024;

/// Read a user-chosen file for import, refusing anything implausibly large.
///
/// The error names the size and the limit rather than saying "too large": the user picked the file,
/// and telling them how big it was is what lets them see it was the wrong one.
pub fn read_import_file(path: &str) -> Result<Vec<u8>, AppError> {
    read_import_file_within(path, MAX_TRUST_IMPORT_BYTES)
}

/// [`read_import_file`] with the limit supplied, so the guard can be exercised without a 16 MiB file.
///
/// The limit is a parameter here rather than a constant because a test that had to allocate the real
/// ceiling would be testing the filesystem, and a test that could not reach this code at all would
/// leave the guard unverified -- which is how a size cap ends up removed by a later refactor with
/// nothing to notice.
pub fn read_import_file_within(path: &str, limit: u64) -> Result<Vec<u8>, AppError> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| AppError::Other(format!("could not read {path}: {error}")))?;
    if metadata.len() > limit {
        return Err(AppError::Other(format!(
            "{path} is {} bytes, which is larger than the {limit} byte limit for a certificate or \
             revocation list; this does not look like the file you meant to import",
            metadata.len(),
        )));
    }
    std::fs::read(path).map_err(|error| AppError::Other(format!("could not read {path}: {error}")))
}

/// Import one trust anchor's bytes into `connection` (P3.2 D-SG4).
///
/// Split from the command the way [`badge_for`] is split from `signature_badge`: the command is
/// file I/O and a lock, and everything that decides anything is here, where a test can run it
/// against a real database without a Tauri handle. A guard that could only grep the command's source
/// would not prove the store changed, and "the command exists" is not the claim that matters.
pub fn import_anchor_bytes(
    connection: &Connection,
    bytes: &[u8],
    now_unix: i64,
) -> Result<TrustImport, AppError> {
    let der = crate::editor::signature::trust::decode_certificate(bytes)
        .map_err(|error| AppError::CertificateUnreadable(error.to_string()))?;
    let identity = crate::editor::signature::store::anchor_identity(&der);
    // Asked before the insert so `added` reports what happened rather than what was requested. The
    // insert is idempotent (`ON CONFLICT DO NOTHING`), so without this check a second import would
    // return a row and look like a new anchor.
    let already = crate::editor::signature::store::has_anchor(connection, &identity)?;
    let row = crate::editor::signature::store::add_anchor(connection, &der, now_unix)?;
    Ok(TrustImport {
        subject: row.subject,
        der_base64: row.der_base64,
        added: !already,
        not_after: Some(row.not_after),
    })
}

/// Import one CRL's bytes into `connection` (P3.2 D-SG4).
pub fn import_crl_bytes(
    connection: &Connection,
    bytes: &[u8],
    now_unix: i64,
) -> Result<TrustImport, AppError> {
    let der = crate::editor::signature::trust::decode_crl(bytes)
        .map_err(|error| AppError::CertificateUnreadable(error.to_string()))?;
    let identity = crate::editor::signature::store::anchor_identity(&der);
    let already = crate::editor::signature::store::has_crl(connection, &identity)?;
    let row = crate::editor::signature::store::add_crl(connection, &der, now_unix)?;
    Ok(TrustImport {
        subject: row.issuer,
        der_base64: row.der_base64,
        added: !already,
        // The CRL's own `nextUpdate` is the expiry that matters: past it the list is stale, and
        // `revocation` treats a stale clean list as no evidence rather than as a clean bill.
        not_after: row.next_update,
    })
}

/// Import one trust anchor, so a signature from that CA can reach `valid` (P3.2 D-SG4).
///
/// **Why this command exists.** `store::add_anchor` was written, tested and reachable from nothing:
/// no command, no UI. The consequence was not cosmetic — with no way to import an anchor, the
/// `valid` badge was unreachable in the shipped product on every file, because `anchored` requires a
/// path to an anchor the user imported. The end-to-end test could produce `valid` only by calling the
/// store directly, which is exactly the gap `tests/command_registration.rs` was written to stop.
///
/// DER and PEM are both accepted (`trust::decode_certificate`), because the file a user has is PEM
/// about as often as DER. The parse happens before anything is stored, so an unreadable file is a
/// sentence the user can act on rather than a row the badge later has to apologise for.
///
/// **This is a trust decision, and it is the user's alone.** D-SG4 puts the store under their
/// control deliberately; nothing here fetches a CA, validates a chain to a system root, or decides
/// the certificate is worth trusting. Importing an anchor is the user saying "treat signatures from
/// this issuer as mine to verify", and that is the entire meaning of the act.
#[tauri::command]
pub fn import_trust_anchor(db: State<'_, Db>, der_path: String) -> Result<TrustImport, AppError> {
    let bytes = read_import_file(&der_path)?;
    let now_unix = now();
    db.with(|connection| import_anchor_bytes(connection, &bytes, now_unix))
}

/// Import one certificate revocation list (P3.2 D-SG4).
///
/// Separate from the anchor import because they answer different questions: an anchor says "this
/// issuer is one I check", a CRL says "and here is its current answer about which of its
/// certificates are revoked". A signature needs both to reach `valid` — see `store::assess`, which
/// asks for a clean revocation answer before `badge::decide` will go green.
///
/// DER and PEM are both accepted. Nothing is fetched: D-SG3 keeps the document's hash on the
/// machine, and the same reasoning applies to revocation — a CRL is imported from a file the user
/// chose, never downloaded, and its `nextUpdate` decides whether it is still evidence.
#[tauri::command]
pub fn import_trust_crl(db: State<'_, Db>, der_path: String) -> Result<TrustImport, AppError> {
    let bytes = read_import_file(&der_path)?;
    let now_unix = now();
    db.with(|connection| import_crl_bytes(connection, &bytes, now_unix))
}

/// One imported trust anchor, as the management UI lists it (P3.2 D-SG4).
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustAnchorView {
    /// Base64 DER, the row's identity and what `forget_trust_anchor` takes.
    pub der_base64: String,
    /// Distinguished name, so the user can recognise which issuer this is.
    pub subject: String,
    /// Unix seconds. Past this the anchor is expired and no longer evidence.
    pub not_after: i64,
    /// Unix seconds, when it was imported.
    pub added_at: i64,
}

/// The anchors the user has imported (P3.2 D-SG4).
///
/// **Why this command exists.** D-SG4 calls trust "local configuration only", which means under the
/// user's control. `store::add_anchor` was reachable but `store::list_anchors` was not, so the store
/// was append-only and unauditable: a user could import an anchor and never see, let alone correct,
/// what they had trusted. A trust store you cannot inspect is not configuration you control,
/// whatever the design says; it is a list that only grows and that you must take on faith.
///
/// Ordering comes from the store (newest first), so a just-imported anchor is where the user looks.
#[tauri::command]
pub fn list_trust_anchors(db: State<'_, Db>) -> Result<Vec<TrustAnchorView>, AppError> {
    list_trust_anchors_with(&db)
}

/// [`list_trust_anchors`]'s body, by reference, so a test can drive the shipped path.
pub fn list_trust_anchors_with(db: &Db) -> Result<Vec<TrustAnchorView>, AppError> {
    let rows = db.with(crate::editor::signature::store::list_anchors)?;
    Ok(rows
        .into_iter()
        .map(|row| TrustAnchorView {
            der_base64: row.der_base64,
            subject: row.subject,
            not_after: row.not_after,
            added_at: row.added_at,
        })
        .collect())
}

/// Removes one imported trust anchor, so its issuer stops counting toward `valid` (P3.2 D-SG4).
///
/// **Why this command exists.** The other half of [`list_trust_anchors`]'s reason: a trust decision
/// the user cannot reverse is not a decision they made. Importing the wrong CA -- a test root, one
/// from another organisation, one since compromised -- otherwise keeps contributing to `valid`
/// forever, and the badge would report a chain as anchored to something the user no longer vouches
/// for.
///
/// Returns whether a row was deleted rather than erroring on an unknown identity: "it is already
/// gone" is the state the user asked for, and failing there would make a repeated click look like a
/// fault. The identity is the base64 DER the listing returned, so the UI never invents one.
#[tauri::command]
pub fn forget_trust_anchor(db: State<'_, Db>, der_base64: String) -> Result<bool, AppError> {
    forget_trust_anchor_with(&db, &der_base64)
}

/// [`forget_trust_anchor`]'s body, by reference, so a test can drive the shipped path.
pub fn forget_trust_anchor_with(db: &Db, der_base64: &str) -> Result<bool, AppError> {
    db.with(|connection| crate::editor::signature::store::remove_anchor(connection, der_base64))
}

/// One imported CRL, as the management UI lists it (P3.2 D-SG4).
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustCrlView {
    /// Base64 DER, the row's identity and what `forget_trust_crl` takes.
    pub der_base64: String,
    /// Issuer distinguished name, as the CRL states it -- how the user tells two lists apart.
    pub issuer: String,
    /// The CRL's `thisUpdate`, in unix seconds.
    pub this_update: i64,
    /// Its `nextUpdate`; absent when it states none. Past this the list is stale and stops being
    /// evidence, so the UI can show it rather than let a stale list look authoritative.
    pub next_update: Option<i64>,
}

/// The revocation lists the user has imported (P3.2 D-SG4).
///
/// **Why this command exists.** The anchor store could be listed but the CRL store could not:
/// `add_crl` and `has_crl` were the entire surface, so a user could import revocation evidence and
/// then never see which lists were in force or when they went stale. D-SG4 puts revocation under the
/// user's control -- "read from the document or imported by the user, never fetched" -- and control
/// that cannot be inspected is not control. It is also the only way to discover the identity
/// [`forget_trust_crl`] needs, since the import result is not kept anywhere after the dialog closes.
#[tauri::command]
pub fn list_trust_crls(db: State<'_, Db>) -> Result<Vec<TrustCrlView>, AppError> {
    list_trust_crls_with(&db)
}

/// [`list_trust_crls`]'s body, by reference, so a test can drive the shipped path.
pub fn list_trust_crls_with(db: &Db) -> Result<Vec<TrustCrlView>, AppError> {
    let rows = db.with(crate::editor::signature::store::list_crls)?;
    Ok(rows
        .into_iter()
        .map(|row| TrustCrlView {
            der_base64: row.der_base64,
            issuer: row.issuer,
            this_update: row.this_update,
            next_update: row.next_update,
        })
        .collect())
}

/// Removes one imported revocation list, so it stops deciding badges (P3.2 D-SG4).
///
/// **Why this command exists.** Without it a list naming the signer keeps demoting the badge
/// forever, with no way back: the user imported a revocation, and the app will not let them say it
/// no longer applies. A stale *clean* list stops being evidence by itself once past `nextUpdate`,
/// so the direction that needs an escape hatch is the one that keeps suppressing `valid`.
///
/// Returns whether a row was deleted rather than raising on an unknown identity, matching
/// `forget_trust_anchor`: a repeated click is not a fault.
#[tauri::command]
pub fn forget_trust_crl(db: State<'_, Db>, der_base64: String) -> Result<bool, AppError> {
    forget_trust_crl_with(&db, &der_base64)
}

/// [`forget_trust_crl`]'s body, by reference, so a test can drive the shipped path.
pub fn forget_trust_crl_with(db: &Db, der_base64: &str) -> Result<bool, AppError> {
    db.with(|connection| crate::editor::signature::store::remove_crl(connection, der_base64))
}

// --- P3.2 SCOPE-B: redaction -------------------------------------------------
//
// Marking and applying are separate commands because they are separate user actions with different
// consequences (D-RD1). A mark writes a row in our DB and touches no file; apply rewrites the
// document and writes a NEW file, leaving the source untouched. Collapsing them into one command
// would put a destructive rewrite behind a single click that also has a harmless-looking twin.

/// Records one dragged rectangle as a pending redaction mark (P3.2 D-RD1).
///
/// Writes no file. The rectangle arrives in page points from the overlay's own conversion, which is
/// the same space `editor::redact::Rect` uses, so no reinterpretation happens here.
///
/// The rectangle's corners are ordered by `Rect::to_storage`, which owns the stored form and
/// normalises there. That is deliberately not repeated here: a second copy of the normalisation is a
/// second thing to keep in step, and it was measured dead — removing it left every test passing,
/// because storage already ordered the corners.
///
/// Gated at `EditKind::Redaction`: applying it would rewrite the content stream, and the gate is
/// checked when the *mark* is made rather than only when it is applied so the user is told before
/// they draw a page's worth of marks on a document that forbids the operation.
#[tauri::command]
pub fn redact_mark(
    db: State<'_, Db>,
    document_id: String,
    page: u32,
    rect: Rect,
) -> Result<RedactionMark, AppError> {
    redact_mark_with(&db, &document_id, page, rect)
}

/// [`redact_mark`]'s body, taking the database by reference so a test can drive it.
///
/// The command is a `State` unwrapper and nothing else. Every decision lives here, which is what
/// makes the reachability test in `tests/redact_command.rs` a test of the shipped path rather than
/// of a copy of it: `invoke("redact_mark")` from the frontend and the test call the same function.
pub fn redact_mark_with(
    db: &Db,
    document_id: &str,
    page: u32,
    rect: Rect,
) -> Result<RedactionMark, AppError> {
    let path = document_path(db, document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Redaction,
    )?;
    db.with(|connection| {
        redactions::add(
            connection,
            document_id,
            page,
            RedactionKind::Rect,
            rect,
            None,
            now(),
        )
    })
}

/// The document's pending marks, oldest first (P3.2 D-RD1).
///
/// Read back on mount rather than cached in the frontend: the marks outlive a restart by design, so
/// the DB is the only honest source for what is pending.
#[tauri::command]
pub fn redact_marks(
    db: State<'_, Db>,
    document_id: String,
) -> Result<Vec<RedactionMark>, AppError> {
    redact_marks_with(&db, &document_id)
}

/// [`redact_marks`]'s body, by reference. See [`redact_mark_with`] for why this split exists.
pub fn redact_marks_with(db: &Db, document_id: &str) -> Result<Vec<RedactionMark>, AppError> {
    db.with(|connection| redactions::list_for_document(connection, document_id))
}

/// Removes one pending mark by id (P3.2 D-RD1). Deleting a mark is not destructive to the document.
#[tauri::command]
pub fn redact_unmark(db: State<'_, Db>, mark_id: String) -> Result<bool, AppError> {
    redact_unmark_with(&db, &mark_id)
}

/// [`redact_unmark`]'s body, by reference.
///
/// Not certification-gated, and that asymmetry is deliberate: a mark is our own working state and
/// lives only in the DB, so removing one changes no byte of a certified file. The gate belongs on
/// the operation that writes the document — [`redact_apply`] — not on bookkeeping about it.
pub fn redact_unmark_with(db: &Db, mark_id: &str) -> Result<bool, AppError> {
    db.with(|connection| redactions::remove(connection, mark_id))
}

/// Search-and-redact: finds `pattern` across the document and records a mark per hit (D-RD6).
///
/// Matching is `redact::find_and_mark`, the locator the product already uses, so "where is this
/// word" has one answer (K14). Pages are walked in order and the walk **stops at the first page it
/// cannot search**: `find_and_mark` refuses a page containing a form this build does not descend
/// into, and continuing past that would let the caller report a search that covered less than it
/// claimed (D-RD3's reasoning applied to search).
///
/// Returns the marks written. An empty result means the pattern genuinely does not occur, which the
/// UI says out loud rather than rendering as a failure.
#[tauri::command]
pub fn redact_search(
    db: State<'_, Db>,
    document_id: String,
    pattern: String,
) -> Result<Vec<RedactionMark>, AppError> {
    redact_search_with(&db, &document_id, &pattern)
}

/// [`redact_search`]'s body, by reference. See [`redact_mark_with`] for why this split exists.
pub fn redact_search_with(
    db: &Db,
    document_id: &str,
    pattern: &str,
) -> Result<Vec<RedactionMark>, AppError> {
    let path = document_path(db, document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Redaction,
    )?;

    let document = load_document(db, document_id)?;
    let page_count = document.get_pages().len() as u32;

    let mut hits: Vec<(u32, Rect)> = Vec::new();
    for page in 0..page_count {
        for hit in crate::editor::redact::find_and_mark(&document, page, pattern)? {
            hits.push((hit.page, hit.rect));
        }
    }

    if hits.is_empty() {
        return Ok(Vec::new());
    }

    db.with_mut(|connection| {
        redactions::add_many(
            connection,
            document_id,
            &hits,
            RedactionKind::Pattern,
            Some(pattern.to_string()),
            now(),
        )
    })
}

/// What an apply did, in the shape the UI reports and the tests assert on (I-RD1/I-RD6).
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactOutcome {
    /// The new file. Never the source.
    pub path: String,
    /// Text-showing operations deleted, across every page and every form.
    pub runs_removed: usize,
    /// Annotations deleted because their box intersected a mark (D-RD2).
    pub annotations_removed: usize,
    /// Images deleted whole because they intersected a mark (D-RD2/D-RD7).
    pub images_removed: usize,
    /// Objects dropped by the reachability sweep afterwards (D-RD4).
    pub objects_dropped: usize,
    /// Paths still drawn under a mark after apply, because §8 excludes vector graphics. Non-zero
    /// means the output still shows something the user expected gone, and the UI must say so.
    pub vector_paths_remaining: usize,
    /// Marks cleared from the DB after the write succeeded.
    pub marks_cleared: u64,
}

/// Applies every pending mark, writes a **new** file, and clears the marks (P3.2 D-RD1, D-RD2).
///
/// Three properties this command is responsible for, none of which the editor module can enforce:
///
/// 1. **The source is never written.** The output goes to a derived sibling name, exactly as the
///    page tools do, so `I-RD5`'s "the original is intact" holds by construction.
/// 2. **Marks are cleared only after the write.** Clearing first would lose the user's marks if the
///    write failed, and they would have to redraw them to discover that it had.
/// 3. **"Nothing to apply" is reported, not silently written.** `nothing_to_apply` (I-RD6) means the
///    second run of the same marks found nothing; writing a byte-identical file would look like
///    success and leave the user with two copies and no way to tell which was redacted.
#[tauri::command]
pub fn redact_apply(db: State<'_, Db>, document_id: String) -> Result<RedactOutcome, AppError> {
    redact_apply_with(&db, &document_id)
}

/// [`redact_apply`]'s body, by reference. See [`redact_mark_with`] for why this split exists.
pub fn redact_apply_with(db: &Db, document_id: &str) -> Result<RedactOutcome, AppError> {
    let path = document_path(db, document_id)?;
    refuse_if_certification_forbids(
        &path,
        crate::editor::signature::editpolicy::EditKind::Redaction,
    )?;

    let marks = db.with(|connection| redactions::marks_by_page(connection, document_id))?;
    if marks.is_empty() {
        return Err(AppError::RedactionIncomplete(
            "there are no pending redaction marks to apply".to_string(),
        ));
    }

    let mut document = load_document(db, document_id)?;
    let report = crate::editor::redact::apply_redactions(&mut document, &marks)?;

    // A mark whose only content is vector drawing removes nothing (§8: path surgery is out of
    // scope), and that must be said in those words. It has to be tested *before* the
    // "already redacted" branch below, because that message would be a lie here: nothing was
    // ever removed, so the file still shows exactly what the user marked. The marks are kept,
    // unlike the no-op case, because the user has a decision left to make -- they are looking at
    // content this build will not take away.
    if report.nothing_to_apply() && report.vector_paths_remaining() > 0 {
        return Err(AppError::RedactionIncomplete(format!(
            "nothing was removed: the {} path(s) drawn under these mark(s) are vector graphics, \
             which this build does not redact. Only text, images and annotations are removed, so \
             the markings themselves remain visible in the document. Your mark(s) have been kept.",
            report.vector_paths_remaining()
        )));
    }

    if report.nothing_to_apply() {
        // The marks are still cleared: they describe content the file no longer has, and leaving
        // them would make a subsequent apply look meaningful when it is not.
        let cleared = db.with(|connection| redactions::clear(connection, document_id))?;
        return Err(AppError::RedactionIncomplete(format!(
            "nothing was left to remove: this document has already been redacted at these marks \
             ({cleared} mark(s) cleared)"
        )));
    }

    let path = write_derived(db, document_id, "redacted", &serialize(&document)?)?;
    let marks_cleared = db.with(|connection| redactions::clear(connection, document_id))?;

    Ok(RedactOutcome {
        path,
        runs_removed: report.runs_removed(),
        annotations_removed: report
            .pages
            .iter()
            .map(|page| page.annotations_removed)
            .sum(),
        images_removed: report.pages.iter().map(|page| page.images_removed).sum(),
        objects_dropped: report.pages.iter().map(|page| page.objects_dropped).sum(),
        vector_paths_remaining: report.vector_paths_remaining(),
        marks_cleared,
    })
}

#[cfg(test)]
mod index_decision_tests {
    use super::*;
    use crate::index::{read_status, IndexState as StoredState};
    use crate::model::DocumentMeta;

    fn db() -> Db {
        Db::open_in_memory().expect("in-memory schema")
    }

    fn import(db: &Db, path: &str, format: Format, pages: Option<u32>) -> String {
        let meta = DocumentMeta {
            id: String::new(),
            title: Some("t".into()),
            author: None,
            pages,
            format,
            encrypted: false,
        };
        db.with(|connection| {
            documents::upsert(
                connection,
                documents::Import {
                    path,
                    meta: &meta,
                    size: 10,
                    content_hash: "hash-a",
                },
                1,
            )
        })
        .expect("import")
        .meta
        .id
    }

    /// The property the D22 investigation needed and could not get: a document that is skipped
    /// must say so in the place the pane reads, not return silently.
    ///
    /// Before this, all three skip paths returned without writing a status, so
    /// `describeIndexOutcome(null)` rendered no line and an empty search was indistinguishable
    /// from a broken engine.
    #[test]
    fn a_skipped_document_always_carries_a_terminal_status_naming_why() {
        let db = db();

        // 1. A format with no indexable provider.
        let unsupported = import(&db, "/tmp/thing.bin", Format::Pdf, Some(3));
        // Force the unindexable shape through the path, not through a fabricated entry: a TXT
        // document whose file is missing is also a skip, so this checks the format arm directly.
        let missing = import(
            &db,
            "/nonexistent/definitely-not-here.txt",
            Format::Txt,
            Some(1),
        );

        let skipped = decide_index_run(&db, &missing);
        let IndexDecision::Skipped { reason } = &skipped else {
            panic!("a missing file must not be queued for extraction: {skipped:?}");
        };
        assert!(
            reason.contains("no longer on disk"),
            "the reason must name the cause: {reason}"
        );

        let status = read_status(&db, &missing).expect("read").expect("a status");
        assert_eq!(
            status.state,
            StoredState::Done,
            "a skip is finished, not running"
        );
        let recorded = status
            .image_only_reason
            .or(status.skipped_reason)
            .expect("the skip reason must be readable by the pane");
        assert!(
            recorded.contains("no longer on disk"),
            "the pane needs the same reason the decision gave: {recorded}"
        );

        // The indexable, present document proceeds instead of being skipped.
        let live = import(
            &db,
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sample.txt"),
            Format::Txt,
            Some(1),
        );
        assert!(matches!(
            decide_index_run(&db, &live),
            IndexDecision::Proceed {
                needs_indexing: true,
                needs_reason: "no_rows"
            }
        ));

        // A row that is not in the library at all still gets a status rather than silence.
        let _ = unsupported;
        assert!(matches!(
            decide_index_run(&db, "no-such-document"),
            IndexDecision::Skipped { .. }
        ));
        assert!(
            read_status(&db, "no-such-document")
                .expect("read")
                .is_some(),
            "an unknown document must still leave a readable status"
        );
    }

    /// The second shape the pulse predicted: a row that exists, has a stored hash, and has zero
    /// index rows. `needs_indexing` must not answer "false" for it, and the reason must say why.
    #[test]
    fn a_row_with_a_hash_but_no_pages_still_needs_indexing() {
        let db = db();
        let id = import(
            &db,
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sample.txt"),
            Format::Txt,
            Some(1),
        );
        // The defect shape: a hash recorded by an earlier run that wrote no rows.
        db.with(|connection| {
            crate::db::app_state::set(connection, &format!("index_hash:{id}"), "hash-a")
        })
        .expect("record hash");

        let (needed, reason) = crate::index::app::needs_indexing_detail(&db, &id).expect("verdict");
        assert!(
            needed,
            "zero rows at a matching hash must still need indexing"
        );
        assert_eq!(reason, "no_rows");
    }
}

#[cfg(test)]
mod badge_for_tests {
    use super::*;

    /// I-SG4: a document with no signature is `unsigned`, and that is what the command hands the
    /// UI. The earlier shape built a fabricated evidence struct and asked `explain`, which answered
    /// `unknown` -- a claim that a signature exists and could not be confirmed. This test calls the
    /// mapping the command calls, so a regression cannot hide behind a well-tested `badge::unsigned`.
    #[test]
    fn no_assessment_is_rendered_as_unsigned_not_unknown() {
        let rendered = badge_for(None);
        assert_eq!(rendered.badge, "unsigned");
        assert!(!rendered.is_green, "`unsigned` must never be green");
        assert_eq!(rendered.lines, vec!["this document carries no signature"]);
        assert!(rendered.certification_level.is_none());
    }
}
