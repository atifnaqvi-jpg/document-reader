pub mod commands;
pub mod db;
pub mod default_pdf;
pub mod editor;
pub mod index;
pub mod library;
pub mod model;
pub mod ocr;
pub mod provider;
pub mod render;
pub mod speech;

use tauri::Manager;

use db::Db;
use render::RenderService;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("cannot resolve app data dir: {e}"))?;

            // The identifier changed in 1.0.1, and `app_data_dir()` is derived from it, so an
            // install that predates the rename has its library one directory across. Copy it
            // across before `Db::open` can create an empty one (D-R4).
            let legacy_dir = data_dir
                .parent()
                .map(|parent| parent.join(editor::migrate::LEGACY_IDENTIFIER));
            let migration = match legacy_dir {
                Some(legacy) => editor::migrate::migrate_legacy_data_dir(&data_dir, &legacy),
                None => editor::migrate::MigrationOutcome::NotNeeded,
            };
            // D-R6: shown once, on the surface the user already reads. It is carried through
            // managed state rather than printed, because a Windows GUI user sees no stderr.
            app.manage(editor::migrate::MigrationNotice::new(migration.notice()));

            let db_path = data_dir.join("library.db");

            let db = Db::open(&db_path).map_err(|e| {
                format!("cannot open library database at {}: {e}", db_path.display())
            })?;
            app.manage(db);
            // One render service for the process: owns the PDFium document handle
            // cache (P1-D5) and the byte-budgeted page raster cache (P1-D3), so both
            // are shared across commands and blocking workers.
            app.manage(std::sync::Arc::new(RenderService::new()));
            // One index service for the process, so "who is indexing this document" is a
            // single answer. Kept separate from `RenderService` because indexing outlives
            // a single render and must be cancellable per document (P1-D6).
            app.manage(std::sync::Arc::new(index::IndexService::new()));
            // P3.5: the bundled recognition engine, resolved once. A failure is *kept* and
            // reported per page rather than discarded, so a broken bundle cannot look like a
            // document with no text (D-C5).
            // `Arc`, like the two services above it: the indexing workers ask for
            // `Arc<OcrEngine>` (`commands::spawn_indexing`), and managed state is looked up by
            // exact type. Managing the bare `OcrEngine` here made every indexing worker panic in
            // `state()` before its first line was written — no trace file, no index, and nothing
            // anywhere saying why (D27).
            app.manage(std::sync::Arc::new(ocr::engine_for_app(app)));
            // P3.11.4: one read-aloud service per process, so a new utterance replaces the
            // previous one and a page turn can stop it (design D5).
            app.manage(std::sync::Arc::new(speech::SpeechService::new(
                std::sync::Arc::new(speech::OsSpeechEngine::new()),
            )));
            // P3.11.6: the per-user default-PDF registration seam (design D7).
            app.manage(std::sync::Arc::new(default_pdf::DefaultPdfService::new(
                std::sync::Arc::new(default_pdf::OsDefaultPdfRegistry),
            )));
            // D27: the last trace-write failure, so the search pane can show *why* there is no
            // line instead of "no trace yet". The write happens on a detached worker, so the
            // reason cannot be a return value.
            // D28: `Arc`, for the same reason as the engine above. `get_index_trace` takes
            // `State<'_, Arc<TraceHealth>>`; managing the bare type made that command fail with
            // "state not managed for field `health`" — the exact defect D27 just fixed one line
            // up. Managed state is matched by exact type, so every reader must agree, not just
            // the first one written.
            app.manage(std::sync::Arc::new(index::trace::TraceHealth::new()));
            // Debounce tickets for the annotation-change event (P2-D11).
            app.manage(editor::events::ChangeTickets::new());
            // Session-scoped document passwords (P2.4 T10): in memory only, zeroised on
            // clear, and never written to SQLite or an event.
            app.manage(editor::session::shared());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::open_document,
            commands::list_library,
            commands::forget_document,
            commands::search,
            commands::add_bookmark,
            commands::list_bookmarks,
            commands::remove_bookmark,
            commands::set_app_state,
            commands::get_app_state,
            commands::get_migration_notice,
            commands::index_document,
            commands::get_index_status,
            commands::get_index_trace,
            commands::get_index_trace_path,
            commands::get_document_page_render,
            commands::get_document_page_text,
            commands::get_document_page_count,
            commands::add_annotation,
            commands::update_annotation,
            commands::set_annotation_status,
            commands::export_xfdf,
            commands::import_xfdf,
            commands::save_xfdf,
            commands::list_annotations,
            commands::list_page_annotations,
            commands::remove_annotation,
            commands::next_save_path,
            commands::restore_annotation,
            commands::save_edits,
            commands::list_form_fields,
            commands::fill_form_field,
            commands::save_form_fields,
            commands::create_form_field,
            commands::create_form_fields,
            commands::detect_form_fields,
            commands::get_accessibility_tree,
            commands::move_reading_order_node,
            commands::autotag_document,
            commands::check_accessibility,
            commands::export_accessibility_report,
            commands::save_accessibility_changes,
            commands::check_pdfa,
            commands::save_pdfa_copy,
            commands::export_pdfa_report,
            commands::print_comments,
            commands::compare_documents,
            commands::export_fdf,
            commands::save_fdf,
            commands::import_fdf,
            commands::overwrite_edits,
            commands::rotate_page,
            commands::delete_pages,
            commands::restore_rotation,
            commands::restore_page,
            commands::move_page,
            commands::extract_pages,
            commands::split_document,
            commands::insert_pages,
            commands::combine_documents,
            commands::crop_pages,
            commands::number_pages,
            commands::compress_availability,
            commands::compress_document,
            commands::export_flattened,
            commands::add_watermark,
            commands::export_page_png,
            commands::get_page_text_runs,
            commands::speak_text,
            commands::stop_speaking,
            commands::default_pdf_status,
            commands::register_default_pdf,
            commands::remove_default_pdf,
            commands::edit_page_text,
            commands::revert_page_text,
            commands::decrypt_copy,
            commands::protect_document,
            commands::forget_password,
            commands::signature_badge,
            commands::save_verification_report,
            commands::signing_ceremony,
            commands::begin_signing_ceremony,
            commands::reject_signing_ceremony,
            commands::list_signature_fields,
            commands::add_signature_field,
            commands::list_signing_certificates,
            commands::sign_document,
            commands::sign_document_with_store_certificate,
            commands::import_trust_anchor,
            commands::import_trust_crl,
            commands::list_trust_anchors,
            commands::forget_trust_anchor,
            commands::list_trust_crls,
            commands::forget_trust_crl,
            commands::redact_mark,
            commands::redact_marks,
            commands::redact_unmark,
            commands::redact_search,
            commands::redact_apply,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the application");
}
