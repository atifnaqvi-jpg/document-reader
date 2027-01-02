//! One source for every test-count pin, and a guard that fails when a carrier disagrees.
//!
//! ## The defect this closes
//!
//! The same number lived in three files as three independent literals. On 2026-11-22 a unit added
//! ten tests, moved the pins in `scripts/ralph/gate.sh`, ran the gate green, pushed, and CI failed
//! -- because `.github/workflows/ci.yml` had its own copy of the ignored count that nothing local
//! could see. The fix for that moved the workflow copy but not the copy inside
//! `tests/ci_workflow.rs`, which reads the workflow as text, so CI failed a second time on the same
//! number. Two red CI runs, no product defect, both from editing one number in one place.
//!
//! The inventory when this file was written, each verified by reading the file:
//!
//! | carrier | pin | was it locally guarded? |
//! |---|---|---|
//! | `scripts/ralph/gate.sh` | four `PIN_*` values | it compares them to measured output |
//! | `.github/workflows/ci.yml` | ignored `-ne`, Linux passed `-lt`, Windows passed `-lt` | only via literals copied into `ci_workflow.rs` |
//! | `.github/workflows/release-windows.yml` | passed `-lt` | **no test read this file at all** |
//! | `src-tauri/tests/ci_workflow.rs` | two literals | it *is* the guard, but from a copy |
//! | `src-tauri/tests/gate_parity.rs` | guards commands, not numbers | n/a |
//!
//! ## The shape of the fix
//!
//! The numbers now live here, once, and every carrier is *verified* against them rather than
//! restated. This follows `gate_parity.rs`, which already solved the same drift for CI's `run:`
//! commands: a correspondence that is declared and checked beats two lists that are hoped to agree.
//!
//! Verification is not the same as generation. Generating the workflow would move the numbers into
//! a build step and make the YAML unreadable in review; verifying keeps each carrier legible while
//! making disagreement a red test. What matters is that a number cannot be edited in two places
//! independently, and after this it cannot be edited in one place at all without this file changing.
//!
//! ## Why the guard is a plain test
//!
//! `gate.sh` runs `cargo test`, so this runs inside the gate. That is deliberate: the gate-vs-CI gap
//! was not a missing check, it was a check the gate did not execute. Putting the pin arithmetic
//! where the gate already looks is what makes "a pin the gate does not govern" impossible rather
//! than merely unlikely.

use std::path::PathBuf;

use serde_json::Value;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri must have a parent directory")
        .to_path_buf()
}

fn read(relative: &str) -> String {
    let path = repo_root().join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

// ---------------------------------------------------------------------------------------------
// The single source. Every carrier below is asserted to agree with these.
// ---------------------------------------------------------------------------------------------

/// `cargo test`, plain shape, on this machine (Linux, PDFium present, LEA fixture present).
///
/// 2026-10-29: 1045 -> 1047, then 1047 -> 1046 when the edit-copy collector was retired (its
/// filename-predicate unit test went with it; see `editor::gc`). Net +1. The D12 pixel guards are
/// `#[ignore]`d, so they move [`PLAIN_IGNORED`] and [`INCLUDED_PASSED`] but not this number. The two are the D11 write-discipline guards in
/// `tests/fillsign_save.rs` (`placing_a_text_box_leaves_the_original_bytes_and_mtime_alone` and
/// `the_save_writes_exactly_one_sibling_and_still_leaves_the_original_alone`). Both are plain
/// tests -- no PDFium -- so they run in every shape and on every platform.
///
/// 2026-11-24: 1042 -> 1045. The three are the D10 leak guards in `model::tests`
/// (`every_kind_serialises_as_a_json_string`, `every_kind_round_trips_through_its_wire_name`,
/// `an_unknown_wire_name_is_refused`). They are unit tests, so they run in both shapes and on
/// both platforms, which is why every carrier below moved by the same three rather than by
/// a platform-specific amount.
/// 2026-12-04 (P3.4): 1052 -> 1118. **+66 in both shapes**, measured on this machine in plain and
/// `--include-ignored` form, with and without `PDFIUM_LIBRARY_PATH` set (identical either way,
/// because no new test renders anything). The 66 are 69 new tests minus the 3 that are `cfg(windows)`:
///
/// * 13 `editor::pages` -- insert, combine, crop, page numbering. Cross-platform.
/// * 12 `editor::compress` outside its stub module -- the signature gate, the flag vector, the
///   exit-code map, the temp-and-rename rule, the `Sidecar` refusals. Cross-platform.
/// * 13 `editor::compress` inside `with_a_stub_engine` -- the ones that drive a child process. That
///   module is `cfg(unix)`, so all 13 count here and none count on Windows.
/// * 20 `tests/compress_acceptance.rs` portable acceptance rows.
/// * 10 `tests/qpdf_bundle.rs` -- the payload record, the bundle declaration and the `externalBin`
///   triple-suffix rule. Cross-platform: they read committed text and, when the payload is present,
///   hash it.
/// * 1 `tests/gate_parity.rs` -- that the two Windows workflows run the tests under the same
///   environment. Cross-platform, and it reads two committed files.
///
/// 13 + 12 + 13 + 20 + 10 + 1 = 69; 69 - 3 = 66. `1237 - 1171 = 66` and `1118 - 1052 = 66` agree,
/// which is the check that the breakdown is the real one rather than arithmetic that lands on the
/// total.
///
/// 2026-12-05 (D22): 1118 -> 1119, and [`INCLUDED_PASSED`] 1238 -> 1239. The test is
/// `compress::tests::with_a_stub_engine::a_briefly_busy_sidecar_is_retried_rather_than_reported`,
/// which reproduces the `ETXTBSY` that failed CI run `47539703154` while passing locally. Both
/// totals move by one because the test is not `#[ignore]`d, so [`PLAIN_IGNORED`] is unchanged.
///
/// 2026-12-06 (P3.5): 1119 -> 1146. The 27 are all new in this phase and accounted for:
/// 11 `ocr::tests` (the TSV parser, the escape refusal, the missing-engine refusals),
/// 6 `index::tests` (the recognition counters and the abort), and 10 `tests/ocr_gates.rs`
/// (the payload record, the hashes, the bundle declaration, the fetch script). The gates file is a
/// separate integration target, so it contributes to this total exactly like the unit tests do.
/// None of the 27 is `#[ignore]`d, so [`PLAIN_IGNORED`] moves only for the rotation gate below.
///
/// 2026-12-07 (P3.5 CI repair): 1146 -> 1148. Two new tests, one per half of the failure that made
/// this phase's CI red on both platforms with nothing measured:
/// `the_windows_only_payload_is_not_declared_in_the_base_config` (`ocr_gates.rs`, the declaration
/// half) and `every_fetched_resource_glob_has_a_fetch_step_in_both_workflows` (`ci_workflow.rs`,
/// the fetch half). Both are cross-platform, so both reach the Linux floor as well.
///
/// 2026-12-13 (P3.6 S2.1): 1214 -> **1216**, +2 in both shapes, measured on this host with the
/// fetched PDFium and a native engine. The two are the rail's stylesheet guards in
/// `tests/app_css_chrome.rs` -- `the_active_rail_mode_is_styled_differently_from_the_inactive_ones`
/// and `the_rail_holder_lays_the_modes_out_beside_the_viewer`. Both read `App.css` as text, so
/// neither needs PDFium and neither is `#[ignore]`d: [`PLAIN_IGNORED`] stays 127 and
/// `1343 - 127 = 1216` is the plain count.
///
/// 2026-12-13 (P3.6 S2.3): 1343 -> **1345**, +2 in both shapes, measured on this host with the
/// fetched PDFium. The two are `tests/app_css_chrome.rs`'s
/// `the_settings_panel_names_the_mode_without_looking_like_a_mode_switch` and its parser test
/// `the_rule_parser_finds_a_rule_and_ignores_a_comment`. Both read `App.css` as text, so neither
/// is `#[ignore]`d and `1345 - 127 = 1218` is the plain count.
///
/// 2026-12-13 (P3.6 S3.1): 1345 -> **1347**, +2 in both shapes, measured on this host. The two are
/// `tests/app_css_chrome.rs`'s `an_open_pane_resizes_the_page_rather_than_landing_below_it` and its
/// parser test `the_rule_parser_finds_one_rule_among_many_and_ignores_comments`. Both read
/// `App.css` as text, so neither is `#[ignore]`d and `1347 - 127 = 1220` is the plain count.
///
/// 2026-12-13 (P3.6 S3.2): 1220 -> **1221**, +1 in both shapes, measured on this host. The one is
/// `tests/app_css_chrome.rs`'s `the_page_notice_overlays_the_page_rather_than_sitting_in_its_layout`.
/// It reads `App.css` as text, so it is not `#[ignore]`d and `1348 - 127 = 1221` holds.
///
/// 2026-12-13 (P3.6 S3.3): 1221 -> **1222**, +1 in both shapes, measured on this host. The one is
/// `tests/app_css_chrome.rs`'s `the_banner_sits_above_the_page_and_shrinks_it`. A cross-platform
/// text read of `App.css`, so it is not `#[ignore]`d and `1349 - 127 = 1222` holds.
///
/// 2026-12-13 (P3.6 S4.1): 1222 -> **1223**, +1 in both shapes, measured on this host. The one is
/// `tests/app_css_chrome.rs`'s `the_catalogue_is_a_flat_grid_under_a_search_field`. A cross-platform
/// text read of `App.css`, so it is not `#[ignore]`d and `1350 - 127 = 1223` holds.
///
/// 2026-12-14 (P3.7d D-2): 1223 -> **1224**, +1 in both shapes, measured on this host. The one is
/// `tests/app_css_chrome.rs`'s `the_focus_mode_still_hides_the_panes_but_not_the_tool_panel`. A
/// cross-platform text read of `App.css`, so it is not `#[ignore]`d: [`PLAIN_IGNORED`] stays 127 and
/// `1351 - 127 = 1224` holds.
///
/// 2026-12-15 (P3.7d D-6): 1224 -> **1227**, +3 in both shapes, measured on this host. The three
/// are `tests/app_css_chrome.rs`'s `every_variable_app_css_uses_resolves_in_tokens_css`,
/// `the_var_parser_reports_a_missing_token_and_accepts_a_fallback` and
/// `the_protect_dialog_paints_an_opaque_background`. All read `App.css` and `tokens.css` as text,
/// so none is `#[ignore]`d and `1354 - 127 = 1227` holds.
///
/// 2026-12-15 (loop-infrastructure): 1227 -> **1229**, +2 in both shapes, measured on this host.
/// The two are `the_prompt_does_not_order_work_the_plan_has_closed` and its parser self-test
/// `the_plan_and_prompt_parsers_read_the_shapes_they_are_given` -- both read `IMPLEMENTATION_PLAN.md`
/// and `PROMPT.md` as text, so neither is `#[ignore]`d and `1356 - 127 = 1229` holds.
///
/// 2026-12-15 (L-9): 1229 -> **1230**, +1 in both shapes, measured on this host. The one is
/// `the_loop_instruction_carriers_quote_the_approved_signature_label`, a cross-platform text read
/// of `export.rs`, `PROMPT.md`, the P3.6a design doc and the plan, so it is not `#[ignore]`d and
/// `1357 - 127 = 1230` holds.
///
/// 2026-12-15 (L-10): 1230 -> **1231**, +1 in both shapes, measured on this host. The one is
/// `the_gate_reading_instruction_matches_how_the_gate_reports_failure`, a cross-platform text read
/// of `gate.sh` and `AGENTS.md`, so it is not `#[ignore]`d and `1358 - 127 = 1231` holds.
///
/// 2026-12-15 (L-11): 1231 -> **1232**, +1 in both shapes, measured on this host. The one is
/// `the_k20_paragraph_matches_the_crash_it_describes`, a cross-platform text read of
/// `textedit_gates.rs` and `AGENTS.md`, so it is not `#[ignore]`d and `1359 - 127 = 1232` holds.
///
/// 2026-12-15 (L-12): 1232 -> **1233**, +1 in both shapes, measured on this host. The one is
/// `the_k20_paragraph_does_not_count_binaries_the_run_never_reached`, a cross-platform text read of
/// both CI workflows and `AGENTS.md`, so it is not `#[ignore]`d and `1360 - 127 = 1233` holds.
///
/// 2026-12-15 (L-13): 1233 -> **1234**, +1 in both shapes, measured on this host. The one is
/// `the_linux_step_comment_states_the_pin_not_a_drifted_count`, a cross-platform text read of
/// `ci.yml`, so it is not `#[ignore]`d and `1361 - 127 = 1234` holds.
///
/// 2026-12-15 (L-14): 1234 -> **1235**, +1 in both shapes, measured on this host. The one is
/// `the_windows_steps_state_the_skip_count_the_tree_carries`, a cross-platform text read of both
/// workflows plus the tree's own `#[ignore]` marks, so it is not `#[ignore]`d and
/// `1362 - 127 = 1235` holds.
/// 2026-12-15 (L-15): 1235 -> **1237**, +2 in both shapes, measured on this host. Both are
/// cross-platform doc reads -- `the_gap_analysis_programme_state_matches_the_tree` and its parser
/// self-test -- so they are not `#[ignore]`d and `1364 - 127 = 1237` holds.
/// 2026-12-15 (L-16): 1237 -> **1239**, +2 in both shapes, measured on this host. The two are
/// `the_phase_plan_states_the_programme_that_shipped_and_the_phases_that_were_ruled` and its parser
/// self-test -- cross-platform reads of `docs/P3-PLAN.md`, `AGENTS.md` and the tree, so neither is
/// `#[ignore]`d and `1366 - 127 = 1239` holds.
/// 2026-12-15 (L-17): 1239 -> **1240**, +1 in both shapes, measured on this host. The one is
/// `the_line_number_pointer_parser_reads_the_shapes_it_is_given`, a cross-platform read of prose,
/// so it is not `#[ignore]`d and `1367 - 127 = 1240` holds.
///
/// 2026-12-16 (L-18): 1240 -> **1241**, +1 in both shapes, measured on this host. The one is
/// `the_release_notes_disclose_the_pre_public_history_migration`, a cross-platform read of
/// `docs/RELEASE-NOTES.md`, so it is not `#[ignore]`d and `1368 - 127 = 1241` holds.
///
/// 2026-12-16 (P3.8.1): 1241 -> **1242**, +1 in both shapes, measured on this host. The one is
/// `the_selectable_text_statement_replaces_the_refusal_and_states_its_limits`, a cross-platform
/// read of `docs/RELEASE-NOTES.md` and `docs/P3.8.1-statement-DESIGN.md`, so it is not
/// `#[ignore]`d and `1369 - 127 = 1242` holds.
/// 2026-12-18 (P3.8.4): 1257 -> **1261**, +4 plain unit tests (layer copy, source refusal,
/// same-word-list, layer pointer). `1391 - 130 = 1261` holds.
/// 2026-12-18 (P3.8.5): 1261 -> **1263**, +2 plain unit tests (per-page outcomes reach the stored
/// status, and a pre-field status still decodes). `1393 - 130 = 1263` holds.
/// 2026-12-17 (P3.8.3): 1242 -> **1257**, +15 in both shapes, measured on this host. The 15 are
/// 6 `editor::ocrgeom` tests, 8 `editor::ocralayer` tests and 1 inherited-rotation test in
/// `editor::pages`; none is `#[ignore]`d, so `1386 - 129 = 1257` holds.
/// 2026-12-18 (C-9 / U-3): 1263 -> **1267**, +4 plain unit tests in `editor::pages` (rotation
/// snapshot/restore explicit and inherited, deleted-page restore at its index and an inherited
/// restore). None is `#[ignore]`d, so `1397 - 130 = 1267` holds.
/// 2026-12-18 (P3.9.1): 1267 -> **1270**, +3 in `tests/sign_save.rs`: two cross-platform
/// signer-seam tests and one `cfg(not(windows))` store-refusal test. None is `#[ignore]`d, so
/// `1400 - 130 = 1270` holds.
/// 2026-12-19 (P3.9.2): 1270 -> **1278**, +8 in `tests/signing_ceremony.rs`: persisted state,
/// reopen mid-ceremony, seal, rejection leaving the file untouched, sealed-not-rejected, restart,
/// the badge default and state-code round-trip. None is `#[ignore]`d, so `1408 - 130 = 1278`.
/// 2026-12-19 (P3.9.3): 1278 -> **1283**, +5 in `tests/signing_ceremony.rs`: ordered steps with
/// timestamps, survival across a reopen, append-only triggers, no duplicate steps, and the
/// UI-edit guard. None is `#[ignore]`d, so `1413 - 130 = 1283` holds.
/// 2026-12-19 (P3.9.4): 1283 -> **1287**, +4 in `tests/verification_report.rs`: the printable PDF
/// with the badge and its limits, the verifier's own evidence lines, every audit step and
/// timestamp in order, and writing the report to disk. None is `#[ignore]`d, so
/// `1417 - 130 = 1287` holds.
/// 2026-12-19 (P3.9.5): 1287 -> **1294**, +7 in `tests/signature_fields.rs`: owner + state,
/// blank-owner refusal, survival across a reopen, sealing marks fields signed, rejection leaves
/// them unsigned, document ownership and state round-trip, and the panel/command-boundary guard.
/// None is `#[ignore]`d, so `1424 - 130 = 1294` holds.
/// 2026-12-19 (P3.9.6): 1294 -> **1301**, +7: six in `tests/partial_signing.rs` (failure state and
/// audit step, reopen persistence, sealed-copy protection, seal/reject clearing, the refused-save
/// end-to-end path, and the `failed` step round-trip) and one in `tests/verification_report.rs`
/// (the report states a stopped or rejected ceremony). None is `#[ignore]`d, so
/// `1431 - 130 = 1301` holds.
/// 2026-12-24: 1303 -> **1304**, +1 in `render.rs::tests` (the sub-1.0 quantised-scale
/// regression test; the 1.8.0 hand-test defect: a fit scale below 1.0 was served the 1.0x
/// raster). 2026-12-23 (P3.10.6): 1301 -> **1303**, +2 in `tests/p3_10_closeout.rs`: the close-out record
/// guard (design note memory table and reachability rows, P3-PLAN row, RELEASE-NOTES §1.8.0) and
/// its parser self-test. Neither is `#[ignore]`d, so `1434 - 131 = 1303` holds.
/// 2026-12-25 (P3.11.5): 1308 -> **1315**, +7 cross-platform `tests/shell_handlers.rs` guards
/// (the manifest, the installer hook, the bundle and both Windows build wirings). None is
/// `#[ignore]`d, so `1446 - 131 = 1315` holds.
/// 2026-12-25 (P3.11.6): 1315 -> **1323**, +6 in `tests/default_pdf.rs` (the registration plan,
/// removal, confirmation guard, register/remove state and failure reporting) and +2 in
/// `tests/p3_11_closeout.rs` (the close-out record and its parser self-test). None is
/// `#[ignore]`d, so `1454 - 131 = 1323` holds.
/// 2026-12-25 (P3.11.4): 1304 -> **1308**, +4 in `tests/reading_aloud.rs` (the fake speech
/// engine seam: page text reaches the engine, blank text is refused, stopping reaches the
/// engine, and an OS failure is reported). None is `#[ignore]`d, so `1439 - 131 = 1308` holds.
/// 2026-12-25 (P3.12.1): 1323 -> **1329**, +6 plain tests in `tests/fillsign_image.rs` (the image XObject, alpha /SMask and JPEG, format refusal, bomb guard, flagged-without-payload refusal and unflagged no-label case). None is `#[ignore]`d, so `PLAIN_IGNORED` stays 131 and `1460 - 131 = 1329` holds.
/// 2026-12-25 (P3.12.2): 1329 -> **1335**, +6 plain tests in `tests/form_authoring.rs` (text authoring + fill after reopen, checkbox/radio, list/dropdown, signature, existing-form preservation, invalid-field refusals). None is `#[ignore]`d, so `1466 - 131 = 1335` holds.
/// 2026-12-26 (P3.12.3): 1335 -> **1342**, +7 plain tests in `tests/barcode_fields.rs` (QR/PDF417 reference vectors, each widget + `/AP` appearance listed, data/capacity refusals, non-fillable, existing-form preservation). None is `#[ignore]`d, so `1473 - 131 = 1342` holds.
/// 2026-12-26 (P3.12.4): 1342 -> **1349**, +7 plain tests in `tests/form_detect.rs` (labelled
/// proposals for text and signature fields, an accepted proposal becomes a fillable real field,
/// a page with no labels proposes nothing, repeated labels get distinct names, proposals stay
/// inside the page box, an out-of-range page is refused, and detection leaves the bytes alone).
/// None is `#[ignore]`d, so `1480 - 131 = 1349` holds.
/// 2026-12-26 (P3.12.5): 1349 -> **1362**, +13 plain tests: 11 in `tests/fdf_form_data.rs` and 2
/// in `tests/p3_12_closeout.rs`. None is `#[ignore]`d, so `1493 - 131 = 1362` holds.
/// 2026-12-27 (hand-test fixes): 1362 -> **1364**, +2 plain tests in `tests/form_authoring.rs`
/// (several fields in one copy, the printed field-name label). None is `#[ignore]`d, so
/// `1495 - 131 = 1364` holds.
/// 2026-12-27 (hand-test round 3): 1364 -> **1371**, +7 plain unit tests (4 in
/// `editor::annotate::appearance`, 1 in `editor::lopdf_write`, 2 in `editor::annotate`) covering
/// dot ink, typed-signature sizing and the label appearance. None is `#[ignore]`d, so
/// `1502 - 131 = 1371` holds.
/// 2026-12-27 (hand-test round 4): 1371 -> **1373**, +2 plain unit tests: the measured-wrap
/// label guard in `editor::annotate::appearance` and the stored-size signature guard in
/// `editor::annotate`. None is `#[ignore]`d, so `1504 - 131 = 1373` holds.
/// 2026-12-28 (P3.13.2): 1381 -> **1386**, +5 plain tests in `tests/text_polish.rs` (multi-line
/// growth onto the following line: the tail-moving case, the single-run case, no room, no word
/// break and no following line). None is `#[ignore]`d, so `1517 - 131 = 1386` holds.
/// 2026-12-28 (P3.13.1): 1373 -> **1381**, +8 plain tests in `tests/text_polish.rs` (the
/// in-refusal alternatives, the `Tz`/`Tf` write and restore, and the error wire shape). None
/// is `#[ignore]`d, so `1512 - 131 = 1381` holds.
/// 2026-12-28 (P3.13.3): 1386 -> **1388**, +2 plain tests in `tests/p3_13_closeout.rs` (the
/// close-out record and its parser self-test). None is `#[ignore]`d, so `1519 - 131 = 1388`
/// holds.
/// 2026-12-28 (P3.13.4): 1388 -> **1391**, +3 plain tests in `tests/text_polish.rs` (merged-run
/// shrink/font-size through the whole merged write, merged-run extend, and the own-words
/// refusal when the shared showing operation cannot be scaled). None is `#[ignore]`d, so
/// `1522 - 131 = 1391` holds.
/// 2026-12-29 (P3.14.3): 1391 -> **1393**, +2 plain tests in `tests/p3_14_closeout.rs` (the
/// close-out record and its parser self-test). None is `#[ignore]`d, so `1524 - 131 = 1393`
/// holds.
/// 2026-12-29 (P3.15.1): 1393 -> **1397**, +4 plain tests in `tests/accessibility.rs` (the tags
/// tree's roles/alt/previews/reading order, an untagged document, a nested subtree, and the
/// no-text figure placeholder). None is `#[ignore]`d, so `1528 - 131 = 1397` holds.
/// 2026-12-30 (P3.15.2): 1397 -> **1402**, +5 plain tests in `tests/accessibility.rs` (the
/// sibling swap, the subtree moving as one unit, the untagged refusal, the first/last refusal,
/// and the new sibling copy leaving the source untouched). None is `#[ignore]`d, so
/// `1533 - 131 = 1402` holds.
/// 2026-12-30 (P3.15.3): 1402 -> **1406**, +4 plain tests in `tests/accessibility.rs`
/// (autotag tags headings/paragraphs/lists/figures with an honest left summary, writes a new
/// copy, refuses an already-tagged document, and refuses a page with nothing to tag). None is
/// `#[ignore]`d, so `1537 - 131 = 1406` holds.
/// 2026-12-30 (P3.15.4): 1406 -> **1415**, +7 plain tests in `tests/accessibility.rs` (the
/// checker's named findings and not-checked list, the figure/table/form-label findings, the
/// compliant document, the reading-order disagreement, the self-contained HTML report, the
/// single-copy /Lang /Title /Alt save, and the empty/unknown/blank refusals) and +2 in
/// `tests/p3_15_closeout.rs` (the close-out record and its parser self-test). None is
/// `#[ignore]`d, so `1546 - 131 = 1415` holds.
/// 2026-12-30 (P3.16.1): 1415 -> **1423**, +8 plain tests in `tests/p316_pdfa.rs` (the plain
/// document's missing XMP/output-intent findings, the JS/embedded-files/NeedAppearances
/// findings, the encrypted fixture, the conformance pass, the clean-document copy, the
/// sibling copy leaving the source untouched, the self-contained report, and the report
/// export without overwriting). None is `#[ignore]`d, so `1554 - 131 = 1423` holds.
/// 2026-12-30 (P3.16.2): 1423 -> **1426**, +3 plain tests in `tests/p316_print.rs` (the
/// comment-summary copy handed to the print verb with author/date/page/type/text, the
/// empty-comment summary page, and the per-page section grouping). None is `#[ignore]`d,
/// so `1557 - 131 = 1426` holds.
/// 2026-12-30 (P3.16.3): 1426 -> **1432**, +6 plain tests in `tests/p316_compare.rs` (identical
/// documents, pages added/removed, reordered pages by text hash, changed runs with before/after,
/// annotations added/removed, and the read-only guarantee). None is `#[ignore]`d,
/// so `1563 - 131 = 1432` holds.
/// 2026-12-30 (P3.16.4): 1432 -> **1434**, +2 plain tests in `tests/p3_16_closeout.rs` (the
/// close-out record and its parser self-test). None is `#[ignore]`d, so `1565 - 131 = 1434`
/// holds.
/// 2027-01-01 (P3.17.1): 1434 -> **1437**, +3 plain tests in `tests/brand_assets.rs` (the
/// icon-set, .pdf-icon and parser self-test guards). None is `#[ignore]`d, so
/// `1568 - 131 = 1437` holds.
/// 2027-01-01 (P3.17.2): 1437 -> **1438**, +1 cross-platform test in `tests/brand_assets.rs`
/// (`the_installer_hook_sets_the_brand_icon_and_the_lockup`). None is `#[ignore]`d, so
/// `1569 - 131 = 1438` holds.
/// 2027-01-01 (P3.17.3): 1438 -> **1440**, +2 cross-platform tests in `tests/brand_assets.rs`
/// (the accent token guard and its parser self-test). None is `#[ignore]`d, so
/// `1571 - 131 = 1440` holds.
/// 2027-01-01 (P3.17.4): 1440 -> **1442**, +2 plain tests in `tests/p3_17_closeout.rs` (the
/// close-out record and its parser self-test). None is `#[ignore]`d, so `1573 - 131 = 1442`
/// holds.
/// 2027-01-02 (P3.18.4): 1442 -> **1443**, +1 focus/disabled token guard in `tests/app_css_chrome.rs`.
/// 2027-01-02 (P3.18.8): 1443 -> **1444**, +1 motion guard in `tests/app_css_chrome.rs`.
pub const PLAIN_PASSED: usize = 1444;
/// `cargo test`, plain shape: tests that carry `#[ignore]`.
///
/// **Unchanged at 119 through P3.4**, deliberately: none of the 66 new tests is `#[ignore]`d.
/// `row_9_*` were `#[ignore]`d at first and became `cfg(windows)` so they could not land here -- an
/// ignored test leaves `--include-ignored` green while row 9 goes unmeasured, which is the silent
/// skip the charter bans.
///
/// 2026-12-06 (P3.5): 120 -> 121. The one is
/// `tests/ocr_gates.rs::a_stored_rotation_is_applied_before_recognition_rasterises_the_page`,
/// `#[ignore]`d because it rasterises through a real PDFium. It is not skipped out of caution: the
/// release notes claim recognition is fed an upright raster, and the gate is what makes that a
/// measurement. It is covered by the `--include-ignored` shape, which the phase gate runs.
///
/// 2026-12-10 (D21): 123 -> 126. The shadowed-page fix added three more, all in
/// `tests/ocr_gates.rs` and all rasterising through a real PDFium: the decorated passport page,
/// the unevenly lit page, and the TSV-shape row. They are ignored on this host because Linux has no
/// PDFium; the Windows jobs run them and assert each one's name in their own output.
///
/// 2026-12-11 (D22): 126 -> 127, `d22_a_page_with_a_partial_text_layer_reports_what_it_did` in
/// `tests/ocr_gates.rs`. Same reason as the three above: it rasterises a fixture through a real
/// PDFium to prove the shipped path counts a partly-text, partly-scanned page correctly. Left
/// ignored here rather than deleted, because it is the only row that pins the hybrid case the
/// user's own documents hit.
/// 2026-12-18 (P3.8.4): 129 -> **130**. The one is `tests/ocr_layer.rs`'s searchable-copy row
/// (PDFium and the recognition payload).
/// 2026-12-17 (P3.8.3): 127 -> **129**. The two are `tests/ocr_layer.rs`'s four-rotation ink
/// measurement and its invisible-layer extraction, both `#[ignore]`d because they rasterise
/// through a real PDFium.
pub const PLAIN_IGNORED: usize = 131;
/// `cargo test -- --include-ignored`: nothing may remain ignored.
///
/// 2026-12-05 (D17): 1237 -> 1238, and [`PLAIN_IGNORED`] 119 -> 120. The one test is
/// `tests/installer_layout.rs::the_installed_layout_matches_what_the_runtime_resolves`, which is
/// `#[ignore]`d because it needs an extracted installer. It exists because 1.5.0's installer
/// contained `qpdf.exe.exe` and no `qpdf.exe`, so compress was dead in the artifact while every
/// source-tree test passed. It asserts nothing when no installer is present, which is why the
/// release workflow separately asserts that it *ran* rather than skipped.
///
/// 2026-12-06 (P3.5): 1239 -> 1267, the same 27 as [`PLAIN_PASSED`] plus the one `#[ignore]`d
/// rotation gate that this shape promotes from ignored to run. `1146 + 121 = 1267`, which is the
/// arithmetic check that the two shapes describe the same tree.
///
/// 2026-12-13 (P3.6 S1.1): 1298 -> **1339**, measured on this host with the fetched PDFium and a
/// native recognition engine (`OCR_EXE=tesseract OCR_TESSDATA=…`). The 41 are the tests P3.5's
/// post-pin repairs and D22/D27 added after `ea814ae` last moved this pin
/// (`5ff521f`, `ffbe200`, `753d606`, `fd6e93b`, `850eb37`, `aa7f858`, `a06f244`). None is a new
/// S1.1 test -- S1.1 is frontend only -- so this is a stale pin brought current, not a feature.
/// The plain shape's `1212` is the same drift seen without `--include-ignored`: `1339 - 127
/// ignored = 1212`, the arithmetic the two shapes must satisfy.
///
/// 2026-12-13 (P3.6 S1.3): 1339 -> **1341**, +2 in both shapes, measured on this host with the
/// fetched PDFium and a native engine. The two are the stylesheet guards in
/// `tests/app_css_chrome.rs` -- `the_active_tab_is_styled_differently_from_the_inactive_ones` and
/// `the_tab_favourite_control_has_a_rule`. Both read `App.css` as text, so neither needs PDFium and
/// neither is `#[ignore]`d: [`PLAIN_IGNORED`] stays 127 and `1341 - 127 = 1214` is the plain count.
///
/// 2026-12-13 (P3.6 S2.1): 1341 -> **1343**, +2 in both shapes, measured here. The same two rail
/// guards as [`PLAIN_PASSED`]: cross-platform text guards, so neither is `#[ignore]`d and
/// `1343 - 127 = 1216` holds.
///
/// 2026-12-13 (P3.6 S3.2): 1347 -> **1348**, +1 in both shapes, measured here. The same notice
/// guard as [`PLAIN_PASSED`]: a cross-platform text read, so it is not `#[ignore]`d and
/// `1348 - 127 = 1221` holds.
///
/// 2026-12-13 (P3.6 S3.3): 1348 -> **1349**, +1 in both shapes, measured here. The same banner
/// guard as [`PLAIN_PASSED`]: a cross-platform `App.css` text read, so `1349 - 127 = 1222` holds.
///
/// 2026-12-13 (P3.6 S4.1): 1349 -> **1350**, +1 in both shapes, measured here. The same catalogue
/// grid guard as [`PLAIN_PASSED`]: a cross-platform `App.css` text read, so `1350 - 127 = 1223`.
///
/// 2026-12-14 (P3.7d D-2): 1350 -> **1351**, +1 in both shapes, measured here. The same focus-mode
/// guard as [`PLAIN_PASSED`]: a cross-platform `App.css` text read, so `1351 - 127 = 1224`.
///
/// 2026-12-15 (P3.7d D-6): 1351 -> **1354**, +3 in both shapes, measured here. The same three
/// `App.css`/`tokens.css` text guards as [`PLAIN_PASSED`], so `1354 - 127 = 1227`.
///
/// 2026-12-15 (loop-infrastructure): 1354 -> **1356**, +2 in both shapes, measured here. The same
/// two plan/prompt text guards as [`PLAIN_PASSED`], so `1356 - 127 = 1229`.
///
/// 2026-12-15 (L-9): 1356 -> **1357**, +1 in both shapes, measured here. The same label-quotation
/// guard as [`PLAIN_PASSED`], so `1357 - 127 = 1230`.
///
/// 2026-12-15 (L-10): 1357 -> **1358**, +1 in both shapes, measured here. The same red-gate
/// instruction guard as [`PLAIN_PASSED`], so `1358 - 127 = 1231`.
///
/// 2026-12-15 (L-11): 1358 -> **1359**, +1 in both shapes, measured here. The same K20-paragraph
/// guard as [`PLAIN_PASSED`], so `1359 - 127 = 1232`.
///
/// 2026-12-15 (L-12): 1359 -> **1360**, +1 in both shapes, measured here. The same binaries-count
/// guard as [`PLAIN_PASSED`], so `1360 - 127 = 1233`.
///
/// 2026-12-15 (L-13): 1360 -> **1361**, +1 in both shapes, measured here. The same Linux-step
/// comment guard as [`PLAIN_PASSED`], so `1361 - 127 = 1234`.
///
/// 2026-12-15 (L-14): 1361 -> **1362**, +1 in both shapes, measured here. The same Windows-step
/// skip-count guard as [`PLAIN_PASSED`], so `1362 - 127 = 1235`.
/// 2026-12-15 (L-15): 1362 -> **1364**, +2 in both shapes, measured here. The same two doc-read
/// guards as [`PLAIN_PASSED`], so `1364 - 127 = 1237`.
/// 2026-12-15 (L-16): 1364 -> **1366**, +2 in both shapes, measured here. The same two phase-plan
/// guards as [`PLAIN_PASSED`], so `1366 - 127 = 1239`.
/// 2026-12-15 (L-17): 1366 -> **1367**, +1 in both shapes, measured here. The same pointer-parser
/// guard as [`PLAIN_PASSED`], so `1367 - 127 = 1240`.
/// 2026-12-16 (L-18): 1367 -> **1368**, +1 in both shapes, measured here. The same release-notes
/// guard as [`PLAIN_PASSED`], so `1368 - 127 = 1241`.
/// 2026-12-16 (P3.8.1): 1368 -> **1369**, +1 in both shapes, measured here. The same P3.8.1
/// wording guard as [`PLAIN_PASSED`], so `1369 - 127 = 1242`.
/// 2026-12-17 (P3.8.3): 1369 -> **1386**, +17 in this shape (the 15 plain plus the 2 ignored),
/// measured on this host. `1386 - 129 = 1257` holds.
/// 2026-12-18 (P3.8.4): 1386 -> **1391**, +5 in this shape (the 4 plain plus the 1 ignored).
/// `1391 - 130 = 1261` holds.
/// 2026-12-18 (P3.8.5): 1391 -> **1393**, +2 plain unit tests, no new ignored tests.
/// `1393 - 130 = 1263` holds.
/// 2026-12-18 (C-9 / U-3): 1393 -> **1397**, the same +4 plain `editor::pages` tests.
/// `1397 - 130 = 1267` holds.
/// 2026-12-18 (P3.9.1): 1397 -> **1400**, the same +3 `tests/sign_save.rs` tests (all plain,
/// none `#[ignore]`d). `1400 - 130 = 1270` holds.
/// 2026-12-19 (P3.9.2): 1400 -> **1408**, the same +8 `tests/signing_ceremony.rs` tests (all
/// plain, none `#[ignore]`d). `1408 - 130 = 1278` holds.
/// 2026-12-19 (P3.9.3): 1408 -> **1413**, the same +5 `tests/signing_ceremony.rs` tests (all
/// plain, none `#[ignore]`d). `1413 - 130 = 1283` holds.
/// 2026-12-19 (P3.9.4): 1413 -> **1417**, the same +4 `tests/verification_report.rs` tests (all
/// plain, none `#[ignore]`d). `1417 - 130 = 1287` holds.
/// 2026-12-19 (P3.9.5): 1417 -> **1424**, the same +7 `tests/signature_fields.rs` tests (all
/// plain, none `#[ignore]`d). `1424 - 130 = 1294` holds.
/// 2026-12-19 (P3.9.6): 1424 -> **1431**, the same +7 partial-signing and report tests (all
/// plain, none `#[ignore]`d). `1431 - 130 = 1301` holds.
/// 2026-12-24: 1434 -> **1435**, the same +1 render regression test. `1435 - 131 = 1304` holds.
/// 2026-12-23 (P3.10.6): 1432 -> **1434**, the same +2 close-out guard tests (all plain, none
/// `#[ignore]`d). `1434 - 131 = 1303` holds.
/// 2026-12-25 (P3.11.6): 1446 -> **1454**, the same +8 plain default-PDF and close-out tests.
/// 2026-12-25 (P3.11.5): 1439 -> **1446**, the same +7 shell-handler registry tests.
/// 2026-12-25 (P3.11.4): 1435 -> **1439**, the same +4 cross-platform read-aloud tests.
/// 2026-12-25 (P3.12.2): 1460 -> **1466**, the same +6 cross-platform form-authoring tests.
/// 2026-12-26 (P3.12.3): 1466 -> **1473**, the same +7 cross-platform barcode-field tests.
/// 2026-12-26 (P3.12.4): 1473 -> **1480**, the same +7 cross-platform form-detect tests.
/// 2026-12-26 (P3.12.5): 1480 -> **1493**, the same +13 cross-platform FDF and close-out tests.
/// 2026-12-27 (hand-test fixes): 1493 -> **1495**, the same +2 cross-platform form-authoring tests.
/// 2026-12-27 (hand-test round 3): 1495 -> **1502**, the same +7 cross-platform unit tests.
/// 2026-12-27 (hand-test round 4): 1502 -> **1504**, the same +2 cross-platform unit tests.
/// 2026-12-28 (P3.13.2): 1512 -> **1517**, the same +5 cross-platform tests.
/// 2026-12-28 (P3.13.1): 1504 -> **1512**, the same +8 cross-platform tests.
/// 2026-12-28 (P3.13.3): 1517 -> **1519**, the same +2 close-out tests.
/// 2026-12-28 (P3.13.4): 1519 -> **1522**, the same +3 cross-platform tests.
/// 2026-12-29 (P3.14.3): 1522 -> **1524**, the same +2 close-out tests.
/// 2026-12-30 (P3.15.2): 1528 -> **1533**, the same +5 cross-platform accessibility tests.
/// 2026-12-30 (P3.15.3): 1533 -> **1537**, the same +4 cross-platform accessibility tests.
/// 2026-12-30 (P3.15.4): 1537 -> **1546**, the same +9 cross-platform accessibility and
/// close-out tests.
/// 2026-12-30 (P3.16.1): 1546 -> **1554**, the same +8 cross-platform PDF/A tests.
/// 2026-12-30 (P3.16.2): 1554 -> **1557**, the same +3 cross-platform comment-summary tests.
/// 2026-12-30 (P3.16.3): 1557 -> **1563**, the same +6 cross-platform compare tests.
/// 2026-12-30 (P3.16.4): 1563 -> **1565**, the same +2 close-out tests.
/// 2027-01-01 (P3.17.1): 1565 -> **1568**, the same +3 brand-asset tests.
/// 2027-01-01 (P3.17.2): 1568 -> **1569**, the same +1 installer-art test.
/// 2027-01-01 (P3.17.3): 1569 -> **1571**, the same +2 accent-token tests.
/// 2027-01-01 (P3.17.4): 1571 -> **1573**, the same +2 close-out tests.
/// 2027-01-02 (P3.18.4): 1573 -> **1574**, the same +1 token guard.
/// 2027-01-02 (P3.18.8): 1574 -> **1575**, the same +1 motion guard.
pub const INCLUDED_PASSED: usize = 1575;
pub const INCLUDED_IGNORED: usize = 0;

/// The Linux CI job runs without PDFium, so every gated test stays ignored. It asserts the ignored
/// count exactly, because a test that silently stops being collected is the failure mode there.
///
/// 2026-12-10 (D21): 123 -> 126, the same three rows as [`PLAIN_IGNORED`]. The Linux host ignores
/// them for the same reason -- no PDFium, no recognition payload -- so this number and the plain
/// shape move together here as they do everywhere else.
///
/// 2026-12-11 (D22): 126 -> 127, the same row as [`PLAIN_IGNORED`]. The Linux job fails on the
/// exact count, so this pin and the workflow's own literal move together or CI says so.
/// 2026-12-18 (P3.8.4): 129 -> **130**, the same [`PLAIN_IGNORED`] row.
/// 2026-12-17 (P3.8.3): 127 -> **129**, the same two [`PLAIN_IGNORED`] rows.
pub const CI_LINUX_IGNORED: usize = 131;

/// The Linux CI job's `passed` floor. This is a *floor*, not an equality, and it had drifted below
/// the tree: it said 959 while the tree reports 1021, so 62 tests could stop being collected before
/// CI noticed. Raised here to the measured value, which is what the file's own comment says the
/// floor is for -- headroom is a floor that cannot fail.
/// 2026-12-13 (P3.6 S2.1): 1214 -> **1216**, the measured plain count; it is a floor, so it must
/// equal the measured value rather than sit under it.
/// 2026-12-13 (P3.6 S3.1): 1218 -> **1220**, the measured plain count.
/// 2026-12-13 (P3.6 S3.2): 1220 -> **1221**, the measured plain count.
/// 2026-12-13 (P3.6 S4.1): 1222 -> **1223**, the measured plain count.
/// 2026-12-14 (P3.7d D-2): 1223 -> **1224**, the measured plain count.
/// 2026-12-15 (P3.7d D-6): 1224 -> **1227**, the measured plain count.
/// 2026-12-15 (loop-infrastructure): 1227 -> **1229**, the measured plain count.
/// 2026-12-15 (L-9): 1229 -> **1230**, the measured plain count.
/// 2026-12-15 (L-10): 1230 -> **1231**, the measured plain count.
/// 2026-12-15 (L-11): 1231 -> **1232**, the measured plain count.
/// 2026-12-15 (L-12): 1232 -> **1233**, the measured plain count.
/// 2026-12-15 (L-13): 1233 -> **1234**, the measured plain count.
/// 2026-12-15 (L-14): 1234 -> **1235**, the measured plain count.
/// 2026-12-15 (L-15): 1235 -> **1237**, the measured plain count.
/// 2026-12-15 (L-16): 1237 -> **1239**, the measured plain count.
/// 2026-12-15 (L-17): 1239 -> **1240**, the measured plain count.
/// 2026-12-16 (L-18): 1240 -> **1241**, the measured plain count.
/// 2026-12-16 (P3.8.1): 1241 -> **1242**, the measured plain count.
/// 2026-12-17 (P3.8.3): 1242 -> **1257**, the measured plain count.
/// 2026-12-18 (P3.8.4): 1257 -> **1261**, the measured plain count.
/// 2026-12-18 (P3.8.5): 1261 -> **1263**, the measured plain count.
/// 2026-12-18 (C-9 / U-3): 1263 -> **1267**, the same +4 plain `editor::pages` tests.
/// 2026-12-18 (P3.9.1): 1267 -> **1270**, the same +3 `tests/sign_save.rs` tests.
/// 2026-12-19 (P3.9.2): 1270 -> **1278**, the same +8 `tests/signing_ceremony.rs` tests.
/// 2026-12-19 (P3.9.3): 1278 -> **1283**, the same +5 `tests/signing_ceremony.rs` tests.
/// 2026-12-19 (P3.9.4): 1283 -> **1287**, the same +4 `tests/verification_report.rs` tests.
/// 2026-12-19 (P3.9.5): 1287 -> **1294**, the same +7 `tests/signature_fields.rs` tests.
/// 2026-12-19 (P3.9.6): 1294 -> **1301**, the same +7 partial-signing and report tests.
/// 2026-12-24: 1303 -> **1304**, the same +1 render regression test. 2026-12-23 (P3.10.6): 1301 -> **1303**, the same +2 close-out guard tests.
/// 2026-12-25 (P3.11.5): 1308 -> **1315**, +7 cross-platform `tests/shell_handlers.rs` guards
/// (the manifest, the installer hook, the bundle and both Windows build wirings). None is
/// `#[ignore]`d, so `1446 - 131 = 1315` holds.
/// 2026-12-25 (P3.11.6): 1315 -> **1323**, the same +8 plain default-PDF and close-out tests.
/// 2026-12-25 (P3.11.5): 1308 -> **1315**, the same +7 shell-handler registry tests.
/// 2026-12-25 (P3.11.4): 1304 -> **1308**, the same +4 read-aloud tests.
/// 2026-12-25 (P3.12.2): 1329 -> **1335**, the same +6 form-authoring tests.
/// 2026-12-26 (P3.12.3): 1335 -> **1342**, the same +7 barcode-field tests.
/// 2026-12-26 (P3.12.4): 1342 -> **1349**, the same +7 form-detect tests.
/// 2026-12-26 (P3.12.5): 1349 -> **1362**, the same +13 cross-platform FDF and close-out tests.
/// 2026-12-27 (hand-test fixes): 1362 -> **1364**, the same +2 cross-platform form-authoring tests.
/// 2026-12-27 (hand-test round 3): 1364 -> **1371**, the same +7 cross-platform unit tests.
/// 2026-12-27 (hand-test round 4): 1371 -> **1373**, the same +2 cross-platform unit tests.
/// 2026-12-28 (P3.13.2): 1381 -> **1386**, the same +5 cross-platform tests.
/// 2026-12-28 (P3.13.1): 1373 -> **1381**, the same +8 cross-platform tests.
/// 2026-12-28 (P3.13.3): 1386 -> **1388**, the same +2 close-out tests.
/// 2026-12-28 (P3.13.4): 1388 -> **1391**, the same +3 cross-platform tests.
/// 2026-12-29 (P3.14.3): 1391 -> **1393**, the same +2 close-out tests.
/// 2026-12-29 (P3.15.1): the Linux floor moves with the plain count, 1393 -> **1397**.
/// 2026-12-30 (P3.15.2): the Linux floor moves with the plain count, 1397 -> **1402**.
/// 2026-12-30 (P3.15.3): the Linux floor moves with the plain count, 1402 -> **1406**.
/// 2026-12-30 (P3.15.4): the Linux floor moves with the plain count, 1406 -> **1415**.
/// 2026-12-30 (P3.16.1): the Linux floor moves with the plain count, 1415 -> **1423**.
/// 2026-12-30 (P3.16.2): the Linux floor moves with the plain count, 1423 -> **1426**.
/// 2026-12-30 (P3.16.3): the Linux floor moves with the plain count, 1426 -> **1432**.
/// 2026-12-30 (P3.16.4): the Linux floor moves with the plain count, 1432 -> **1434**.
/// 2027-01-01 (P3.17.4): the Linux floor moves with the plain count, 1440 -> **1442**.
/// 2027-01-02 (P3.18.4): the Linux floor moves with the plain count, 1442 -> **1443**.
/// 2027-01-02 (P3.18.8): the Linux floor moves with the plain count, 1443 -> **1444**.
pub const CI_LINUX_PASSED_FLOOR: usize = 1444;

/// The shipping target's floor, **measured on Windows** (run 47918935886, 2026-12-07, SHA `66900a3`:
/// `PDFium tests ran: 1249 passed, 0 ignored`).
///
/// It is [`INCLUDED_PASSED`] minus twenty, minus three, plus three: `1269 - 20 - 3 + 3 = 1249`. The
/// difference from the Linux count is accounted for rather than absorbed, and both directions are
/// named:
///
/// * **-20** `cfg(unix)` compress tests that cannot exist on Windows: 14 in `editor::compress`'s
///   `with_a_stub_engine` module plus 6 acceptance rows (row_2 x3, row_3 x2, row_4 x1). They all
///   stand a POSIX shell in for qpdf, and Windows has none. The count is unchanged by D22's new
///   test for exactly this reason: `ETXTBSY` has no Windows equivalent, so the retry is a branch
///   that cannot run there and the test that forces it is `#[cfg(unix)]`.
/// * **-3** pre-existing non-Windows tests: `tests/signing_store.rs`'s
///   `listing_refuses_off_windows_rather_than_reporting_an_empty_store` and
///   `tests/signing_certificates.rs`'s
///   `a_non_windows_build_refuses_the_certificate_store_instead_of_reporting_none`
///   (`#[cfg(not(windows))]`), and `tests/embed_acceptance.rs`'s
///   `row1_the_embedded_subset_renders_through_poppler` (`#[cfg(unix)]`).
/// * **+3** `cfg(windows)` row_9 tests, which need the real bundled sidecar and so cannot run on
///   Linux at all.
///
/// **2026-12-06 (P3.5): 1219 -> 1247.** Derived, **not measured** — no Windows run exists for this
/// tree yet, and saying so is the point: the number is [`INCLUDED_PASSED`] moved by the same
/// accounted-for delta as before. The 27 new tests are all cross-platform (the payload record reads
/// files, the rotation gate needs PDFium on either target), so the -20 -3 +3 difference is unchanged
/// except for the +1 rotation gate, which is `#[ignore]`d on Linux and runs on Windows where its
/// `--include-ignored` equivalent is executed. **The first Windows run after this lands must be
/// compared against 1249, and this comment replaced with the measured figure.** Done: see the
/// 2026-12-07 entry below, run 47918935886.
///
/// **2026-12-07 (CI repair): 1247 -> 1249, and now MEASURED.** The two new guards
/// (`ocr_gates.rs`'s base-config check and `ci_workflow.rs`'s fetch-step check) are cross-platform,
/// so both reach the Windows floor as well and the -20 -3 +3 delta is unchanged.
///
/// Measured on run 47918935886, SHA `66900a3`: `PDFium tests ran: 1249 passed, 0 ignored.` The
/// derivation above predicted 1249 exactly, which is worth recording precisely because it is the
/// weaker claim of the two: the two Windows runs before it (47911035828 and its predecessor) died in
/// the build script having executed nothing, so they are not counter-evidence for it either. A
/// prediction confirmed on the first run that could run at all is evidence; a prediction never
/// exercised is not.
///
/// **This was derived before it was measured**, and the derivation was right while the code it
/// described was broken: row 9 had never executed on any platform. Making it execute took three
/// runs and found two genuine defects (a `cargo check` failure from the `externalBin` name, and
/// compress holding an open handle on its own output, which made the feature unusable on Windows).
/// The number held; that is not the same as the feature working, which is why the measurement is
/// recorded here with its run id rather than the arithmetic alone.
///
/// A floor that does not name that arithmetic is a floor nobody can check.
///
/// 2026-12-13 (P3.6 S1.1): 1277 -> **1318**, derived from the measured Linux include-ignored
/// count (1339) by the same accounted-for delta the arithmetic guard below asserts: `1339 - 3
/// (pre-existing non-Windows) - 20 (P3.4 POSIX-shell compress) + 3 (P3.4 Windows-only row 9) - 1
/// (P3.5 `cfg(unix)` tsv refusal) = 1318`. Every term is unchanged, because none of the 41
/// tests that moved `INCLUDED_PASSED` is platform-gated. It has not yet run on Windows; the
/// first shipping-target run after this lands must be compared to 1318 and the comment replaced
/// with the measured figure, exactly as the 2026-12-07 entry did for 1249.
///
/// 2026-12-13 (P3.6 S1.3): 1318 -> **1320**, +2 because the two new guards above are cross-platform
/// (they read `App.css` as text) and so reach this floor exactly as they reach Linux's. The
/// accounted-for delta is unchanged: `1341 - 3 - 20 + 3 - 1 = 1320`. Still derived, not yet run on
/// Windows; the same instruction applies -- compare the first shipping-target run to 1320 and
/// replace this with the measured figure.
///
/// 2026-12-13 (P3.6 S2.1): 1320 -> **1322**, +2 because the rail's two CSS guards are cross-platform
/// and reach this floor exactly as they reach Linux's. The accounted-for delta is unchanged:
/// `1343 - 3 - 20 + 3 - 1 = 1322`. Still derived, not yet run on Windows; compare the first
/// shipping-target run to 1322 and replace this with the measured figure.
///
/// 2026-12-13 (P3.6 S2.3): 1322 -> **1324**, +2 for the same reason -- the two new `App.css` guards
/// are cross-platform text reads. The accounted-for delta is unchanged: `1345 - 3 - 20 + 3 - 1 =
/// 1324`. Still derived, not yet run on Windows; compare the first shipping-target run to 1324 and
/// replace this with the measured figure.
///
/// 2026-12-13 (P3.6 S3.1): 1324 -> **1326**, +2 for the same reason -- the two new `App.css` guards
/// are cross-platform text reads. `1347 - 3 - 20 + 3 - 1 = 1326`. Still derived, not yet run on
/// Windows; compare the first shipping-target run to 1326.
///
/// 2026-12-13 (P3.6 S3.2): 1326 -> **1327**, +1 for the same reason -- the notice guard is a
/// cross-platform `App.css` text read. The accounted-for delta is unchanged: `1348 - 3 - 20 + 3 -
/// 1 = 1327`. Still derived, not yet run on Windows; compare the first shipping-target run to 1327.
///
/// 2026-12-13 (P3.6 S3.3): 1327 -> **1328**, +1 for the same reason -- the banner guard is a
/// cross-platform `App.css` text read. The accounted-for delta is unchanged: `1349 - 3 - 20 + 3 -
/// 1 = 1328`. Still derived, not yet run on Windows; compare the first shipping-target run to 1328.
///
/// 2026-12-13 (P3.6 S4.1): 1328 -> **1329**, +1 for the same reason -- the catalogue grid guard is a
/// cross-platform `App.css` text read. The accounted-for delta is unchanged: `1350 - 3 - 20 + 3 -
/// 1 = 1329`. Still derived, not yet run on Windows; compare the first shipping-target run to 1329.
///
/// 2026-12-14 (P3.7d D-2): 1329 -> **1330**, +1 for the same reason -- the focus-mode guard is a
/// cross-platform `App.css` text read. The accounted-for delta is unchanged: `1351 - 3 - 20 + 3 -
/// 1 = 1330`. Still derived, not yet run on Windows; compare the first shipping-target run to 1330.
///
/// 2026-12-15 (P3.7d D-6): 1330 -> **1333**, +3 for the same reason -- the three new guards are
/// cross-platform `App.css`/`tokens.css` text reads. `1354 - 3 - 20 + 3 - 1 = 1333`.
///
/// 2026-12-15 (loop-infrastructure): 1333 -> **1335**, +2 for the same reason -- the two new guards
/// are cross-platform plan/prompt text reads. `1356 - 3 - 20 + 3 - 1 = 1335`.
///
/// 2026-12-15 (L-9): 1335 -> **1336**, +1 for the same reason -- the label-quotation guard is a
/// cross-platform text read. `1357 - 3 - 20 + 3 - 1 = 1336`.
///
/// 2026-12-15 (L-10): 1336 -> **1337**, +1 for the same reason -- the red-gate instruction guard is
/// a cross-platform text read. `1358 - 3 - 20 + 3 - 1 = 1337`.
///
/// 2026-12-15 (L-11): 1337 -> **1338**, +1 for the same reason -- the K20-paragraph guard is a
/// cross-platform text read. `1359 - 3 - 20 + 3 - 1 = 1338`.
///
/// 2026-12-15 (L-12): 1338 -> **1339**, +1 for the same reason -- the binaries-count guard reads
/// both workflows and `AGENTS.md` as text, so it is cross-platform. `1360 - 3 - 20 + 3 - 1 = 1339`.
///
/// 2026-12-15 (L-13): 1339 -> **1340**, +1 for the same reason -- the Linux-step comment guard is a
/// cross-platform text read of `ci.yml`. `1361 - 3 - 20 + 3 - 1 = 1340`.
///
/// 2026-12-15 (L-14): 1340 -> **1341**, +1 for the same reason -- the Windows-step skip-count guard
/// reads both workflows and the tree as text, so it is cross-platform.
/// `1362 - 3 - 20 + 3 - 1 = 1341`.
///
/// 2026-12-15 (L-15): 1341 -> **1343**, +2 for the same reason -- both new guards read
/// `docs/P3-GAP-ANALYSIS.md` and `AGENTS.md` as text, so they reach this floor exactly as they
/// reach Linux's. `1364 - 3 - 20 + 3 - 1 = 1343`.
/// 2026-12-15 (L-16): 1343 -> **1345**, +2 for the same reason -- both new guards read committed
/// text. `1366 - 3 - 20 + 3 - 1 = 1345`.
/// 2026-12-15 (L-17): 1345 -> **1346**, +1 for the same reason -- the new pointer-parser guard
/// reads committed text. `1367 - 3 - 20 + 3 - 1 = 1346`.
/// 2026-12-16 (L-18): 1346 -> **1347**, +1 for the same reason -- the release-notes guard reads
/// committed text. `1368 - 3 - 20 + 3 - 1 = 1347`.
/// 2026-12-16 (P3.8.1): 1347 -> **1348**, +1 for the same reason -- the P3.8.1 wording guard reads
/// committed text. `1369 - 3 - 20 + 3 - 1 = 1348`.
/// 2026-12-17 (P3.8.3): 1348 -> **1365**, +17 for the 15 plain unit tests and 2 PDFium-gated tests
/// added by the layer and mapping guards. `1386 - 3 - 20 + 3 - 1 = 1365`.
/// 2026-12-18 (P3.8.4): 1365 -> **1370**, +4 plain unit tests and +1 PDFium-and-engine-gated test.
/// `1391 - 3 - 20 + 3 - 1 = 1370`.
/// 2026-12-18 (P3.8.5): 1370 -> **1372**, +2 plain unit tests, same accounted-for delta.
/// `1393 - 3 - 20 + 3 - 1 = 1372`.
/// 2026-12-18 (C-9 / U-3): 1372 -> **1376**, +4 plain unit tests, same accounted-for delta.
/// `1397 - 3 - 20 + 3 - 1 = 1376`.
/// 2026-12-18 (P3.9.1): 1376 -> **1378**, +2 cross-platform tests; the third new test is
/// `cfg(not(windows))` and subtracts one. `1400 - 3 - 20 + 3 - 1 - 1 = 1378`.
/// 2026-12-19 (P3.9.2): 1378 -> **1386**, the same +8 cross-platform `tests/signing_ceremony.rs`
/// tests. `1408 - 3 - 20 + 3 - 1 - 1 = 1386`.
/// 2026-12-19 (P3.9.3): 1386 -> **1391**, the same +5 cross-platform
/// `tests/signing_ceremony.rs` tests. `1413 - 3 - 20 + 3 - 1 - 1 = 1391`.
/// 2026-12-19 (P3.9.4): 1391 -> **1395**, the same +4 cross-platform
/// `tests/verification_report.rs` tests. `1417 - 3 - 20 + 3 - 1 - 1 = 1395`.
/// 2026-12-19 (P3.9.5): 1395 -> **1402**, the same +7 cross-platform
/// `tests/signature_fields.rs` tests. `1424 - 3 - 20 + 3 - 1 - 1 = 1402`.
/// 2026-12-19 (P3.9.6): 1402 -> **1409**, the same +7 cross-platform partial-signing and report
/// tests. `1431 - 3 - 20 + 3 - 1 - 1 = 1409`.
/// 2026-12-24: 1412 -> **1413**, the same +1 cross-platform render regression test.
/// `1435 - 3 - 20 + 3 - 1 - 1 = 1413`. 2026-12-23 (P3.10.6): 1409 -> **1412**, the same +2
/// cross-platform close-out guard tests.
/// 2026-12-25 (P3.11.6): 1424 -> **1432**, the same +8 cross-platform default-PDF and close-out
/// tests. `1454 - 3 - 20 + 3 - 1 - 1 = 1432`.
/// 2026-12-25 (P3.11.5): 1417 -> **1424**, the same +7 cross-platform shell-handler tests.
/// `1446 - 3 - 20 + 3 - 1 - 1 = 1424`.
/// 2026-12-25 (P3.11.4): 1413 -> **1417**, the same +4 cross-platform read-aloud tests.
/// `1439 - 3 - 20 + 3 - 1 - 1 = 1417`.
/// 2026-12-25 (P3.12.2): 1438 -> **1444**, the same +6 cross-platform form-authoring tests.
/// `1466 - 3 - 20 + 3 - 1 - 1 = 1444`.
/// 2026-12-26 (P3.12.3): 1444 -> **1451**, the same +7 cross-platform barcode-field tests.
/// `1473 - 3 - 20 + 3 - 1 - 1 = 1451`.
/// 2026-12-26 (P3.12.4): 1451 -> **1458**, the same +7 cross-platform form-detect tests.
/// `1480 - 3 - 20 + 3 - 1 - 1 = 1458`.
/// 2026-12-26 (P3.12.5): 1458 -> **1471**, the same +13 cross-platform FDF and close-out tests.
/// `1493 - 3 - 20 + 3 - 1 - 1 = 1471`.
/// 2026-12-27 (hand-test fixes): 1471 -> **1473**, the same +2 cross-platform form-authoring
/// tests. `1495 - 3 - 20 + 3 - 1 - 1 = 1473`.
/// 2026-12-27 (hand-test round 3): 1473 -> **1480**, the same +7 cross-platform unit tests.
/// `1502 - 3 - 20 + 3 - 1 - 1 = 1480`.
/// 2026-12-27 (hand-test round 4): 1480 -> **1482**, the same +2 cross-platform unit tests.
/// `1504 - 3 - 20 + 3 - 1 - 1 = 1482`.
/// 2026-12-28 (P3.13.2): 1490 -> **1495**, the same +5 cross-platform tests.
/// `1517 - 3 - 20 + 3 - 1 - 1 = 1495`.
/// 2026-12-28 (P3.13.1): 1482 -> **1490**, the same +8 cross-platform tests.
/// `1512 - 3 - 20 + 3 - 1 - 1 = 1490`.
/// 2026-12-28 (P3.13.3): 1490 -> **1497** (`1519 - 3 - 20 + 3 - 1 - 1 = 1497`), the same +2
/// cross-platform close-out tests.
/// 2026-12-28 (P3.13.4): 1497 -> **1500** (`1522 - 3 - 20 + 3 - 1 - 1 = 1500`), the same +3
/// cross-platform tests.
/// 2026-12-29 (P3.14.3): 1500 -> **1502** (`1524 - 3 - 20 + 3 - 1 - 1 = 1502`), the same +2
/// cross-platform close-out tests.
/// 2026-12-29 (P3.15.1): 1502 -> **1506** (`1528 - 3 - 20 + 3 - 1 - 1 = 1506`), the same +4
/// cross-platform accessibility tests.
/// 2026-12-30 (P3.15.2): 1506 -> **1511** (`1533 - 3 - 20 + 3 - 1 - 1 = 1511`), the same +5
/// cross-platform accessibility tests.
/// 2026-12-30 (P3.15.3): 1511 -> **1515** (`1537 - 3 - 20 + 3 - 1 - 1 = 1515`), the same +4
/// cross-platform accessibility tests.
/// 2026-12-30 (P3.15.4): 1515 -> **1524** (`1546 - 3 - 20 + 3 - 1 - 1 = 1524`), the same +9
/// cross-platform accessibility and close-out tests.
/// 2026-12-30 (P3.16.1): 1524 -> **1532** (`1554 - 3 - 20 + 3 - 1 - 1 = 1532`), the same +8
/// cross-platform PDF/A tests.
/// 2026-12-30 (P3.16.2): 1532 -> **1535** (`1557 - 3 - 20 + 3 - 1 - 1 = 1535`), the same +3
/// cross-platform comment-summary tests.
/// 2026-12-30 (P3.16.3): 1535 -> **1541** (`1563 - 3 - 20 + 3 - 1 - 1 = 1541`), the same +6
/// cross-platform compare tests.
/// 2026-12-30 (P3.16.4): 1541 -> **1543** (`1565 - 3 - 20 + 3 - 1 - 1 = 1543`), the same +2
/// close-out tests.
/// 2027-01-01 (P3.17.1): 1543 -> **1546** (`1568 - 3 - 20 + 3 - 1 - 1 = 1546`), the same +3
/// brand-asset tests.
/// 2027-01-01 (P3.17.2): 1546 -> **1547** (`1569 - 3 - 20 + 3 - 1 - 1 = 1547`), the same +1
/// installer-art test.
/// 2027-01-01 (P3.17.3): 1547 -> **1549** (`1571 - 3 - 20 + 3 - 1 - 1 = 1549`), the same +2
/// accent-token tests.
/// 2027-01-01 (P3.17.4): 1549 -> **1551** (`1573 - 3 - 20 + 3 - 1 - 1 = 1551`), the same +2
/// close-out tests.
/// 2027-01-02 (P3.18.4): 1551 -> **1552** (`1574 - 3 - 20 + 3 - 1 - 1 = 1552`), the same +1 token guard.
/// 2027-01-02 (P3.18.8): 1552 -> **1553** (`1575 - 3 - 20 + 3 - 1 - 1 = 1553`), the same +1 motion guard.
pub const CI_WINDOWS_PASSED_FLOOR: usize = 1553;

// ---------------------------------------------------------------------------------------------
// Parsing helpers. Each carrier is read as the artifact it is -- shell, YAML, Rust -- rather than
// through a shared regex that would let a mis-parse look like agreement.
// ---------------------------------------------------------------------------------------------

/// Reads `PIN_NAME=<n>` from a shell script.
fn shell_pin(text: &str, name: &str) -> usize {
    let prefix = format!("{name}=");
    let line = text
        .lines()
        .find(|line| line.trim_start().starts_with(&prefix))
        .unwrap_or_else(|| panic!("{name} is not assigned anywhere in the script"));
    text_of(line, &prefix)
}

fn text_of(line: &str, prefix: &str) -> usize {
    line.trim()
        .trim_start_matches(prefix)
        .parse()
        .unwrap_or_else(|e| panic!("{prefix} is not a number: {e}"))
}

/// Reads the integer out of `if [ "$name" -ne N ]`, scoped to the step whose body contains
/// `anchor`. Scoping matters: the workflow has several numeric assertions and a bare `-ne` search
/// would happily match the wrong one -- `$LASTEXITCODE -ne 0` in particular -- and report agreement
/// it never checked. The variable name is part of the marker for the same reason.
fn ci_assertion(text: &str, anchor: &str, variable: &str) -> usize {
    let step_start = text
        .find(anchor)
        .unwrap_or_else(|| panic!("no step contains the anchor {anchor:?}"));
    let body = &text[step_start..];
    let marker = format!("\"${variable}\" -");
    let at = body
        .find(&marker)
        .unwrap_or_else(|| panic!("the step at {anchor:?} has no \"${variable}\" assertion"));
    let tail = &body[at + marker.len()..];
    // Skip the operator itself (`ne`/`lt`) to reach the number.
    let after_op = tail
        .find(' ')
        .unwrap_or_else(|| panic!("malformed assertion at {anchor:?}"));
    let digits: String = tail[after_op..]
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    digits
        .parse()
        .unwrap_or_else(|e| panic!("the assertion at {anchor:?} has no number: {e}"))
}

/// Reads the integer out of `if ($name -lt N) {`, the PowerShell spelling used by the Windows
/// job and the release workflow. Kept separate from [`ci_assertion`] rather than generalised: the
/// two shells put the bracket in different places, and one regex spanning both is how a mis-parse
/// starts looking like agreement.
fn powershell_assertion(text: &str, anchor: &str, variable: &str) -> usize {
    let step_start = text
        .find(anchor)
        .unwrap_or_else(|| panic!("no step contains the anchor {anchor:?}"));
    let body = &text[step_start..];
    let marker = format!("(${variable} -");
    let at = body
        .find(&marker)
        .unwrap_or_else(|| panic!("the step at {anchor:?} has no \"${variable}\" assertion"));
    let tail = &body[at + marker.len()..];
    let digits: String = tail
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    digits
        .parse()
        .unwrap_or_else(|e| panic!("the assertion at {anchor:?} has no number: {e}"))
}

fn ci_workflow() -> String {
    read(".github/workflows/ci.yml")
}

fn gate_script() -> String {
    read("scripts/ralph/gate.sh")
}

/// The gate names `Gate::name` declares, read from the enum's `name` method.
///
/// This is the single source of truth for what a "never weaken a gate" instruction list must
/// name. It is scoped to the `name` method's body (from `fn name(self)` to the next doc comment,
/// `/// A short, calm sentence`) because the same `Gate::Variant => …` shape appears in
/// `message()` without a string on the right, and a bare scan for `=> "` would pick up unrelated
/// arms.
fn declared_gate_names(source: &str) -> std::collections::BTreeSet<String> {
    let start = source
        .find("fn name(self)")
        .expect("textedit.rs must define `Gate::name`");
    let end = source[start..]
        .find("/// A short, calm sentence")
        .expect("the `name` method must be followed by the `message` doc comment")
        + start;
    let mut names = std::collections::BTreeSet::new();
    for line in source[start..end].lines() {
        if let Some(arrow) = line.find("=> \"") {
            let after = &line[arrow + 4..];
            let close = after
                .find('"')
                .expect("a `Gate::name` arm must quote its identifier");
            names.insert(after[..close].to_string());
        }
    }
    names
}

/// The gate names an instruction file's "Never weaken a gate" rule lists, inside its backticked
/// parenthetical. Scoping to that parenthetical is deliberate: both files mention gate names in
/// other prose, and `contains` over the whole file would pass against a rule whose *list* is
/// wrong.
fn named_gates_in_weaken_rule(text: &str) -> std::collections::BTreeSet<String> {
    let rule = text
        .find("Never weaken")
        .expect("the instruction file must carry a `Never weaken … gate` rule");
    let open = text[rule..]
        .find('(')
        .expect("the weaken rule must open a backticked gate list")
        + rule;
    let close = text[open..]
        .find(')')
        .expect("the weaken rule's gate list must close")
        + open;
    text[open + 1..close]
        .split('`')
        .skip(1)
        .step_by(2)
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Guards. One per carrier, so a red names the file that disagrees rather than "a pin moved".
// ---------------------------------------------------------------------------------------------

/// The gate's four pins are the source values themselves, so this asserts the file says what this
/// file says. It is the one carrier that can fail without a number changing elsewhere.
///
/// It also holds the **loop's own instruction files** to the same source. Those are carriers in
/// exactly the sense this file exists for: they state gate counts, and nothing read them, so they
/// drifted. `scripts/ralph/PROMPT.md` is injected verbatim as every iteration's initial message
/// (`run-iteration.sh` reads it), and `AGENTS.md` is the rule file a human and an agent read first.
/// When this guard was written the prompt still said the gate expects `525 passed, 93 ignored` and
/// `618 passed, 0 ignored` against pins of `1223 / 127` and `1350 / 0`, and `AGENTS.md` still called
/// the ignored pin 74 and "exactly 76". A stale number in the instruction file is worse than a
/// stale comment in code: it tells a *correct* run it is a count change and should halt.
#[test]
fn the_gate_and_the_loop_instructions_carry_the_same_pins_as_this_file() {
    let gate = gate_script();
    assert_eq!(
        shell_pin(&gate, "PIN_PLAIN_PASSED"),
        PLAIN_PASSED,
        "gate.sh's plain passed pin and this file disagree; the gate would pass a tree this file \
         calls wrong"
    );
    assert_eq!(shell_pin(&gate, "PIN_PLAIN_IGNORED"), PLAIN_IGNORED);
    assert_eq!(shell_pin(&gate, "PIN_IGNORED_PASSED"), INCLUDED_PASSED);
    assert_eq!(shell_pin(&gate, "PIN_IGNORED_IGNORED"), INCLUDED_IGNORED);

    let prompt = read("scripts/ralph/PROMPT.md");
    for expected in [
        format!("# {PLAIN_PASSED} passed, {PLAIN_IGNORED} ignored"),
        format!("# {INCLUDED_PASSED} passed, {INCLUDED_IGNORED} ignored"),
    ] {
        assert!(
            prompt.contains(&expected),
            "scripts/ralph/PROMPT.md must state `{expected}` -- it is the text injected into every \
             iteration, so a stale count there tells a correct run it is a count change and should \
             halt. The prompt's gate block disagrees with this file's pins."
        );
    }

    // `AGENTS.md` states the ignored pin twice in its standing rules: as prose ("The N
    // `#[ignore]`d tests") and as the workflow's number ("exactly N ignored"). Both must be the
    // measured count, not the count they held when the rule was written.
    let agents = read("AGENTS.md");
    for expected in [
        format!("The {PLAIN_IGNORED} `#[ignore]`d tests"),
        format!("exactly {CI_LINUX_IGNORED} ignored"),
    ] {
        assert!(
            agents.contains(&expected),
            "AGENTS.md must state `{expected}` -- its standing rule on `--include-ignored` quotes \
             the ignored pin, and a stale number there misstates what the gate enforces."
        );
    }

    // `README.md`'s PDFium note is the fourth instruction-shaped carrier: it tells a developer what
    // a correct `--include-ignored` run produces. It used to quote an *unpinned* bare-run failure
    // count ("367 passed, 26 failed"), which no test read and which had drifted ~380 tests from the
    // tree -- the same defect class as `PROMPT.md`/`AGENTS.md` above, one file over. It now carries
    // the **pinned** suite count instead, so the same source of truth governs it. The negative
    // assertion names the exact stale reading that went unmeasured, so it cannot quietly return.
    let readme = read("README.md");
    assert!(
        readme.contains(&format!(
            "{INCLUDED_PASSED} passed, {INCLUDED_IGNORED} ignored"
        )),
        "README.md must state the pinned suite count `{INCLUDED_PASSED} passed, {INCLUDED_IGNORED} \
         ignored` in its PDFium note -- it tells a developer what a correct `--include-ignored` run \
         yields, and a stale number there is the drift this file exists to make red."
    );
    // The negative assertion names the *whole* stale reading, not its first two words: a bare
    // `367 passed` is a substring of the correct `1367 passed`, so the prefix form failed on the
    // pinned count it was meant to protect the moment the count reached four digits. Mutation-
    // verified by restoring `367 passed, 26 failed` to `README.md`.
    assert!(
        !readme.contains("367 passed, 26 failed"),
        "README.md still quotes the stale bare-run reading `367 passed, 26 failed`, which was \
         measured at `021124b` and has drifted ~380 tests; state the pinned suite count instead"
    );

    // `PROMPT.md` and `scripts/ralph/README.md` each carry a "Never weaken a gate" rule, and each
    // lists the gates it forbids weakening. That list is an instruction-shaped carrier too: an
    // iteration that reads it is told which refusals it may not relax. Both drifted. Each named
    // `simple-font`, which the enum **renamed to `font-encoding` at P2.7.5** -- so the rule
    // forbade weakening a gate that no longer exists -- and both omitted `mirrored-text` and
    // `degenerate-text`, which are real refusals a later P2.7.4 change could have quietly
    // relaxed with nothing reading the rule. The source of truth is `Gate::name`; the rule must
    // name exactly that set, no more and no less.
    let textedit_source = read("src-tauri/src/editor/textedit.rs");
    let declared = declared_gate_names(&textedit_source);
    // Assert the parser found the whole enum, not a subset: a `=> "` scan that silently matched
    // one arm would make the equality below pass against a rule missing seven gates.
    assert!(
        declared.len() >= 9,
        "the gate-name parser found only {} arm(s) in `Gate::name`; it is reading the wrong \
         region or the enum lost gates",
        declared.len()
    );
    for file in ["scripts/ralph/PROMPT.md", "scripts/ralph/README.md"] {
        let text = read(file);
        let listed = named_gates_in_weaken_rule(&text);
        let missing: Vec<_> = declared.difference(&listed).cloned().collect();
        let extra: Vec<_> = listed.difference(&declared).cloned().collect();
        assert!(
            missing.is_empty() && extra.is_empty(),
            "{file}'s `Never weaken a gate` list disagrees with `Gate::name`: missing \
             {missing:?}, naming gates that no longer exist {extra:?}. The rule is what an \
             iteration reads before relaxing a refusal, so it must name exactly the live gates."
        );
    }

    // Coverage for the two parsers, fed a hand-written *defect* sample so a broken parser fails
    // here rather than returning a plausible set. The weaken-rule helper must read only the
    // backticked names inside the parenthetical -- the same words appear in prose around it, and
    // a whole-file `contains` would pass against a rule whose list is wrong.
    let defect_rule = "2. **Never weaken a gate** (`fits-width`, `simple-font`, `not-subset`). A \
                       task that needs to is a design change; `mirrored-text` is mentioned here \
                       in prose but must not be counted, because it is outside the list.";
    assert_eq!(
        named_gates_in_weaken_rule(defect_rule),
        std::collections::BTreeSet::from([
            "fits-width".to_string(),
            "simple-font".to_string(),
            "not-subset".to_string(),
        ]),
        "the weaken-rule parser must read the parenthetical list and ignore gate names in prose"
    );
    // The enum helper must stop at the `message` doc comment and ignore the `Gate::Variant => {`
    // arms there, which carry no identifier string.
    let defect_enum = "fn name(self) -> &'static str {\n\
                       \x20   match self {\n\
                       \x20       Gate::A => \"alpha\",\n\
                       \x20       Gate::B => \"beta\",\n\
                       \x20   }\n\
                       }\n\
                       /// A short, calm sentence\n\
                       pub fn message(self) -> &'static str {\n\
                       \x20   match self { Gate::A => \"prose\", Gate::B => \"more\" }\n\
                       }";
    assert_eq!(
        declared_gate_names(defect_enum),
        std::collections::BTreeSet::from(["alpha".to_string(), "beta".to_string()]),
        "the enum parser must read only the `name` method's quoted arms, not `message`"
    );
}

/// The Linux job's ignored count. This is the pin that failed CI twice.
#[test]
fn the_linux_job_ignores_exactly_the_known_tests() {
    let workflow = ci_workflow();
    assert_eq!(
        ci_assertion(&workflow, "name: Tests", "ignored"),
        CI_LINUX_IGNORED,
        "the Linux job asserts a different ignored count than this file; adding an #[ignore]d test \
         moves both or neither"
    );
}

/// The Linux `passed` floor, raised to the measured tree so it can fail again.
#[test]
fn the_linux_floor_is_the_measured_tree_not_headroom() {
    let workflow = ci_workflow();
    assert_eq!(
        ci_assertion(&workflow, "name: Tests", "passed"),
        CI_LINUX_PASSED_FLOOR,
        "the Linux passed floor is not the measured count; a floor below the tree cannot notice \
         tests that stopped being collected, which is the only thing it exists to do"
    );
}

/// The comment block directly above the Linux job's `Tests` step, whitespace-collapsed.
///
/// The `#` lines run contiguously up to the step; walking back from `- name: Tests` until a
/// non-comment line gives exactly that block. Returns `None` when the step is gone, so a deleted
/// step fails as a lost measurement rather than agreeing by reading nothing.
fn linux_tests_step_comment(source: &str) -> Option<String> {
    let anchor = source.find("- name: Tests")?;
    let before = &source[..anchor];
    // `source[..anchor]` ends mid-line: its last line is the indentation before `- name: Tests`,
    // which is not a comment. Discard that partial line first, or the walk-back stops on it and
    // collects nothing -- the exact trap the `release-windows.yml` comment guard records.
    let before = before.rfind('\n').map_or("", |newline| &before[..newline]);
    let comment: Vec<&str> = before
        .lines()
        .rev()
        .take_while(|line| line.trim_start().starts_with('#'))
        .collect();
    if comment.is_empty() {
        return None;
    }
    let block: String = comment.into_iter().rev().collect::<Vec<_>>().join("\n");
    Some(collapse_ws(&block))
}

/// The number of PDFium-gated tests the Linux-step comment says never execute on Linux, read from
/// the token immediately before `PDFium-gated tests`.
///
/// The input must be whitespace-collapsed. Returns `None` when the sentence is gone, so deleting it
/// fails the guard instead of passing without reading. A numeral anywhere else in the comment
/// cannot satisfy it, because the read is bounded to the single token before the phrase.
fn linux_pdfium_gated_count(comment: &str) -> Option<usize> {
    let marker = " PDFium-gated tests";
    let at = comment.find(marker)?;
    comment[..at]
        .split_whitespace()
        .last()?
        .trim_matches(|c: char| !c.is_ascii_alphanumeric())
        .parse()
        .ok()
}

/// The bare-run failure count the Linux-step comment quotes, if it quotes one.
///
/// The defect shape is `yields 26 failures`. That reading was measured on a much older tree and
/// drifted by ~80 failures; it is the same class as the `367 passed` reading L-2 removed from
/// `README.md`. A count of failures from a run nobody re-measures is not a fact about this tree.
/// The correction states the mechanism and the pinned ignored count instead, so this returns
/// `None`. A numeral anywhere before `failures` is caught, so re-adding an estimate fails here.
fn linux_unpinned_failure_claim(comment: &str) -> Option<usize> {
    comment
        .split_whitespace()
        .scan(None::<&str>, |prev, word| {
            let prior = *prev;
            *prev = Some(word);
            Some((prior, word))
        })
        .filter(|(_, word)| word.trim_matches(|c: char| !c.is_ascii_alphabetic()) == "failures")
        .find_map(|(prior, _)| {
            prior?
                .trim_matches(|c: char| !c.is_ascii_alphanumeric())
                .parse::<usize>()
                .ok()
        })
}

/// The Linux-step comment that explains why `--include-ignored` is absent quoted two numbers the
/// tree denies: `81` PDFium-gated tests (the pin in the step below is `PLAIN_IGNORED`, 127) and
/// `26` failures for a bare run (measured at HEAD, a bare `--include-ignored` fails on the order of
/// a hundred tests, all PDFium-dependent, not 26).
///
/// Neither number had a reader. The comment sits directly above an assertion of the real pin, so a
/// reader saw `81` over `127` in the same step and had no way to tell which was current. This is
/// the L-1…L-12 class one carrier further: an instruction-shaped comment stating a count the tree
/// denies. The guard holds the gated count to the pin and forbids the unpinned failure reading.
#[test]
fn the_linux_step_comment_states_the_pin_not_a_drifted_count() {
    let workflow = ci_workflow();
    // Precondition: the step that owns the pin must still assert it. If the assertion moved, the
    // comment guard would be reading a comment about a step that no longer enforces anything.
    assert_eq!(
        ci_assertion(&workflow, "name: Tests", "ignored"),
        PLAIN_IGNORED,
        "precondition: the Linux `Tests` step must still assert the ignored pin; the comment below \
         is held to that pin"
    );
    let comment = linux_tests_step_comment(&workflow).expect(
        "the Linux `Tests` step no longer has a comment block above it. That block is the only \
         place the `--include-ignored` rationale is stated; deleting it to quiet this guard \
         leaves the asymmetry unexplained.",
    );

    assert_eq!(
        linux_pdfium_gated_count(&comment),
        Some(PLAIN_IGNORED),
        "the Linux-step comment states a PDFium-gated count that disagrees with the ignored pin \
         (`{PLAIN_IGNORED}`) asserted in the very step below it. An earlier version said 81 over a \
         pin of 127; a comment a reader trusts must state the number the step enforces."
    );
    assert_eq!(
        linux_unpinned_failure_claim(&comment),
        None,
        "the Linux-step comment quotes a bare-run failure count. That reading was taken on an old \
         tree and has drifted by ~80 failures; like the `367 passed` reading L-2 removed from \
         README.md, an unpinned failure count is not a fact about this tree. State the mechanism \
         and the pinned ignored count instead."
    );

    // Parser coverage, defect sample included. The defect shape must be *found* so the assertions
    // above can reject it; the corrected prose must read as no failure claim; and a comment with no
    // count at all must return `None`, so a deleted sentence fails loudly.
    let defect = "the 81 PDFium-gated tests never execute on Linux, and running this job with \
                  `--include-ignored` yields 26 failures, all `PdfiumUnavailable`";
    assert_eq!(
        linux_pdfium_gated_count(defect),
        Some(81),
        "the parser must read the defect's 81, or the guard above cannot reject it"
    );
    assert_eq!(
        linux_unpinned_failure_claim(defect),
        Some(26),
        "the parser must read the defect's 26 failures, or the negative assertion is vacuous"
    );
    let corrected = "the 127 PDFium-gated tests never execute on Linux (the pinned ignored count, \
                     asserted below)";
    assert_eq!(linux_pdfium_gated_count(corrected), Some(127));
    assert_eq!(
        linux_unpinned_failure_claim(corrected),
        None,
        "the corrected prose quotes no failure count"
    );
    assert_eq!(
        linux_pdfium_gated_count("the tests never execute on Linux"),
        None,
        "a sentence without a count returns `None`, so deleting the count fails the guard"
    );
}

/// The run of `#` lines directly above the step whose header contains `anchor`, whitespace-collapsed.
///
/// Returns `None` when the step is gone, so a deleted step fails as a lost measurement rather than
/// agreeing by reading nothing. The partial line before the header is discarded first: slicing at
/// a marker ends mid-line at the indentation, and a walk-back from there collects nothing -- the
/// trap both the `release-windows.yml` and `ci.yml` comment guards record.
fn step_comment(source: &str, anchor: &str) -> Option<String> {
    let at = source.find(anchor)?;
    let before = &source[..at];
    let before = before.rfind('\n').map_or("", |newline| &before[..newline]);
    let comment: Vec<&str> = before
        .lines()
        .rev()
        .skip_while(|line| {
            let t = line.trim();
            t.is_empty() || t.starts_with("- name:") || t.starts_with("name:")
        })
        .take_while(|line| line.trim_start().starts_with('#'))
        .collect();
    if comment.is_empty() {
        return None;
    }
    Some(collapse_ws(
        &comment.into_iter().rev().collect::<Vec<_>>().join("\n"),
    ))
}

/// The number a comment says a plain `cargo test` would *skip*, read as the first numeral within
/// four tokens of the verb `skip`.
///
/// The token must be exactly `skip`: a substring search also matches `silently-skipped` earlier in
/// the same block, and then the "first numeral after it" is whatever numeral happens to come next
/// rather than the one the sentence states. Bounding the read to the four tokens that follow the
/// verb keeps it attached to the claim it is checking.
///
/// Returns `None` when the sentence is gone or states no numeral, so deleting the count fails the
/// guard instead of passing without reading.
fn skipped_test_count(comment: &str) -> Option<usize> {
    let tokens: Vec<&str> = comment.split_whitespace().collect();
    tokens.iter().enumerate().find_map(|(i, word)| {
        if word.trim_matches(|c: char| !c.is_ascii_alphanumeric()) != "skip" {
            return None;
        }
        tokens[i + 1..].iter().take(4).find_map(|candidate| {
            let token = candidate.trim_matches(|c: char| !c.is_ascii_alphanumeric());
            token.parse::<usize>().ok()
        })
    })
}

/// The `#[ignore]`d tests, split by whether the shipping target compiles them: `(on_windows,
/// compiled_out)`.
///
/// A test is absent from a Windows binary when a `cfg(unix)` or `cfg(not(windows))` gate sits on it,
/// above or below the `#[ignore]`. The gate can precede the mark (`embed_acceptance.rs` writes
/// `#[cfg(unix)]` then `#[ignore]`), so both directions are read.
fn ignored_tests_by_platform() -> (usize, usize) {
    let root = repo_root().join("src-tauri");
    let mut sources = Vec::new();
    let tests = root.join("tests");
    for entry in std::fs::read_dir(&tests).expect("read src-tauri/tests") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_some_and(|e| e == "rs") {
            sources.push(path);
        }
    }
    let mut stack = vec![root.join("src")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read a src directory") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                sources.push(path);
            }
        }
    }

    let (mut on_windows, mut compiled_out) = (0, 0);
    for path in sources {
        let text = std::fs::read_to_string(&path).expect("read a source file");
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if !line.trim_start().starts_with("#[ignore") {
                continue;
            }
            let mut attrs: Vec<&str> = Vec::new();
            for prior in lines[..i].iter().rev() {
                let t = prior.trim();
                if t.starts_with("#[") {
                    attrs.push(t);
                } else if t.starts_with("///") || t.starts_with("//") {
                    continue;
                } else {
                    break;
                }
            }
            for later in lines[i + 1..].iter() {
                let t = later.trim();
                if t.starts_with("#[") {
                    attrs.push(t);
                } else if t.starts_with("//") {
                    continue;
                } else {
                    break;
                }
            }
            let gated = attrs.iter().any(|a| {
                a.contains("cfg(unix)")
                    || a.contains("cfg(not(windows))")
                    || a.contains("cfg(target_os")
            });
            if gated {
                compiled_out += 1;
            } else {
                on_windows += 1;
            }
        }
    }
    (on_windows, compiled_out)
}

/// Both Windows-side steps explain `--include-ignored` with a count of the tests a plain run would
/// skip -- and both counts are stale. `ci.yml` said *"skip all 79 of them"* (the pin at `50f5682`,
/// 2026-10-29) and `release-windows.yml` said *"skip 71 tests"* (the pin at `e0fa40e`). The ignored
/// pin has been **127** since D22, and L-13 corrected only the *Linux*-side comment in the same
/// file.
///
/// The number a reader would act on is not `PLAIN_IGNORED` but the tests a Windows binary actually
/// carries: the `cfg(unix)` poppler render is `#[ignore]`d *and* absent there. So the expectation
/// is derived from the tree, not restated -- every `#[ignore]`, less the ones a platform gate
/// compiles out -- and tied back to the pin so a future `#[ignore]` cannot leave these comments
/// behind silently.
#[test]
fn the_windows_steps_state_the_skip_count_the_tree_carries() {
    let (on_windows, compiled_out) = ignored_tests_by_platform();
    assert_eq!(
        on_windows + compiled_out,
        PLAIN_IGNORED,
        "the tree now carries {} `#[ignore]`d tests but the pin is {PLAIN_IGNORED}; a test was \
         added or removed without the pin moving, so this guard would be reading the wrong tree",
        on_windows + compiled_out
    );
    assert_eq!(
        compiled_out, 1,
        "only the `cfg(unix)` poppler render is both `#[ignore]`d and absent on Windows. If that \
         changed, the two comments below (and AGENTS.md's parenthetical) need re-reading."
    );

    let ci = ci_workflow();
    let ci_comment = step_comment(&ci, "- name: Assert the PDFium tests actually ran").expect(
        "the ci.yml Windows job no longer carries the comment explaining `--include-ignored`. It \
         is where the skipped-test count and the captured-stdout lesson live; deleting it to quiet \
         this guard leaves the rationale unstated.",
    );
    assert_eq!(
        skipped_test_count(&ci_comment),
        Some(on_windows),
        "ci.yml's Windows step states a count of tests a plain `cargo test` would skip that the \
         tree denies: a Windows binary carries {on_windows} `#[ignore]`d tests (the pin is \
         {PLAIN_IGNORED}, less the `cfg(unix)` poppler render). An earlier version said 79 over a \
         pin that had already reached 127."
    );

    let release = read(".github/workflows/release-windows.yml");
    let release_comment = step_comment(&release, "- name: Assert the PDFium tests actually ran")
        .expect(
            "release-windows.yml no longer carries the comment explaining `--include-ignored`. \
             The release path is the one whose green suite ships an installer; it must say what a \
             plain run would skip.",
        );
    assert_eq!(
        skipped_test_count(&release_comment),
        Some(on_windows),
        "release-windows.yml's step states a count of tests a plain `cargo test` would skip that \
         the tree denies: a Windows binary carries {on_windows} `#[ignore]`d tests. It said 71, \
         the pin at `e0fa40e`, two pin moves before D22."
    );

    // Parser coverage, defect shapes included. Both observed sentences must be *found*, so the
    // assertions above can reject them; the corrected prose must read the derived count; and a
    // sentence with no count must return `None`, so deleting the number fails loudly.
    assert_eq!(
        skipped_test_count("so a plain `cargo test` would skip all 79 of them and the only"),
        Some(79),
        "the parser must read the defect's 79, or the guard above cannot reject it"
    );
    assert_eq!(
        skipped_test_count("step would skip 71 tests and the only evidence they ran"),
        Some(71),
        "the parser must read the release workflow's defect too"
    );
    assert_eq!(
        skipped_test_count(&format!("a plain run would skip all {on_windows} of them")),
        Some(on_windows),
        "the corrected prose must read its number, or a vacuous pass is possible"
    );
    assert_eq!(
        skipped_test_count("a plain run would skip every ignored test"),
        None,
        "a sentence without a numeral returns `None`, so deleting the count fails the guard"
    );
}

/// The Windows floor in `ci.yml`, on the shipping target.
#[test]
fn the_windows_floor_is_the_measured_count() {
    let workflow = ci_workflow();
    let job = workflow
        .split("Windows compile check + render smoke (shipping target)")
        .nth(1)
        .expect("the Windows job must exist");
    assert_eq!(
        powershell_assertion(job, "Assert the PDFium tests actually ran", "passed"),
        CI_WINDOWS_PASSED_FLOOR,
        "the Windows floor disagrees with this file"
    );
}

/// `release-windows.yml`'s floor, which **no test read** before this one. It builds the installer,
/// so a wrong floor here ships a build nobody validated.
#[test]
fn the_release_workflow_floor_matches_the_shipping_floor() {
    let release = read(".github/workflows/release-windows.yml");
    assert_eq!(
        powershell_assertion(&release, "Assert the PDFium tests actually ran", "passed"),
        CI_WINDOWS_PASSED_FLOOR,
        "the release workflow runs the same suite as CI's Windows job on the same target, so its \
         floor must be the same number; two floors for one suite is how one of them gets stale"
    );
}

/// The comment above `release-windows.yml`'s floor states the number that line enforces.
///
/// This exists because the comment had already drifted: it said "Measured at 1141" while the
/// assertion below it enforced 1154. The guard above cannot see that, because it only parses the
/// `-lt` value -- a stale *explanation* passes every check that reads the code. That is the same
/// class of defect as a design doc citing a renamed test: plausible, and wrong when read.
///
/// So the prose is held to the number. Editing the floor without editing the comment is now red,
/// which is the only thing that keeps a rationale attached to the value it justifies.
#[test]
fn the_release_workflow_comment_states_the_floor_it_enforces() {
    let release = read(".github/workflows/release-windows.yml");
    let anchor = release
        .find("Assert the PDFium tests actually ran")
        .expect("the release workflow must still assert the PDFium tests ran");
    let step = &release[anchor..];
    let assertion = step
        .find("$passed -lt")
        .expect("the assertion must follow its own comment");
    // The comment block is the run of `#` lines immediately above the assertion. The match
    // starts at `$passed`, mid-line, so the partial line it sits on is discarded first --
    // the first version of this guard kept it, found a non-comment line, and collected
    // nothing at all, failing on its own bug rather than on the workflow's.
    let line_start = step[..assertion]
        .rfind('\n')
        .map_or(0, |newline| newline + 1);
    let comment: String = step[..line_start]
        .lines()
        .rev()
        .skip_while(|line| line.trim().is_empty())
        .take_while(|line| line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n");

    assert!(
        comment.contains(&CI_WINDOWS_PASSED_FLOOR.to_string()),
        "the comment above release-windows.yml's floor does not state the number it enforces \
         ({CI_WINDOWS_PASSED_FLOOR}). A comment justifying a different number is how the previous \
         one came to say 1141 above an assertion of 1154.\n--- comment found ---\n{comment}"
    );
}

/// The two Rust literals in `ci_workflow.rs` are a *copy* of the workflow text. They must equal the
/// source here, otherwise that guard is checking the workflow against a third opinion.
#[test]
fn the_workflow_text_guard_agrees_with_the_source() {
    let guard = read("src-tauri/tests/ci_workflow.rs");

    // `tests_step.contains("ne N")` pins the ignored count.
    let ne_at = guard
        .find("contains(\"ne ")
        .expect("ci_workflow.rs must pin the ignored count");
    let ne_digits: String = guard[ne_at + "contains(\"ne ".len()..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    assert_eq!(
        ne_digits.parse::<usize>().unwrap(),
        CI_LINUX_IGNORED,
        "ci_workflow.rs pins a different ignored count than this file"
    );

    // `if [ "$passed" -lt N ]` pins the Linux floor as a literal string. The needle is a raw
    // string because the guard file itself uses `r#"..."#`; escaping it here would search for
    // backslashes the file does not contain.
    let needle = r#"if [ "$passed" -lt "#;
    let lt_at = guard
        .find(needle)
        .expect("ci_workflow.rs must pin the Linux passed floor as a literal");
    let lt_digits: String = guard[lt_at + needle.len()..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    assert_eq!(
        lt_digits.parse::<usize>().unwrap(),
        CI_LINUX_PASSED_FLOOR,
        "ci_workflow.rs pins a different Linux floor than this file"
    );
}

/// The arithmetic in the Windows comment is real: the Windows floor is the Linux include-ignored
/// count, less everything Windows cannot run, plus everything Linux cannot run.
///
/// Asserted as a fact about the numbers rather than trusted as prose, because a comment cannot be
/// wrong out loud. Before P3.4 there was only one term (3 tests compiled out off Linux); the compress
/// unit was the first to add a term in the *other* direction, so the sum is written out rather than
/// collapsed into a single subtraction that would silently absorb the growth.
#[test]
fn the_windows_count_is_the_linux_count_less_the_tests_that_are_linux_only() {
    // Pre-existing: two `cfg(not(windows))` certificate-store refusals and the `cfg(unix)` poppler
    // render. None of the three compiles on Windows.
    let pre_existing_linux_only = 3;
    // P3.4: the 14 `editor::compress` tests in `with_a_stub_engine` plus the 6 acceptance rows
    // that drive a child process (`row_2` x3, `row_3` x2, `row_4` x1). All 20 need a POSIX shell to
    // stand a stub in for qpdf, which is the only way to exercise the real `Command` path without
    // the Windows-only binary. D22's ETXTBSY test is the 14th: Windows has no such errno, so the
    // branch it forces cannot run there.
    let p34_unix_only = 20;
    // P3.4: the three `row_9_*` rows that require the real bundled sidecar, which exists on the
    // shipping platform and nowhere else. They are `cfg(windows)` rather than `#[ignore]`d so that a
    // Linux `--include-ignored` run cannot report them as passing.
    let p34_windows_only = 3;
    // P3.5: `ocr_gates::plain_text_from_the_engine_fails_the_page_instead_of_emptying_it` is
    // `cfg(unix)` because it stands a stub `tesseract` shell script in for the engine to prove the
    // tsv fallback is refused rather than silently emptying the page. Windows has no POSIX shell,
    // so the test does not compile there at all.
    //
    // This term was missing until the OCR proof step was added, and the omission is *why* the
    // arithmetic drifted: the guard was reading INCLUDED_PASSED at 1287, a number the tree had
    // already left at 1296, so a one-test error stayed invisible underneath a nine-test staleness.
    // A floor that is wrong in both directions can still compare equal to a wrong constant.
    let p35_unix_only = 1;
    // P3.9.1: the store-refusal test in `tests/sign_save.rs` is `cfg(not(windows))`; the other
    // two signer-seam tests are cross-platform.
    let p39_linux_only = 1;

    assert_eq!(
        INCLUDED_PASSED - pre_existing_linux_only - p34_unix_only + p34_windows_only
            - p35_unix_only
            - p39_linux_only,
        CI_WINDOWS_PASSED_FLOOR,
        "the Windows floor must be the Linux include-ignored count, less the tests compiled out \
         off Linux, plus the tests that only the shipping platform can run -- and each term must \
         be explained rather than absorbed"
    );
}

/// The Linux floor cannot exceed what the tree reports, or CI would fail on a correct commit. It
/// also cannot sit below it, which is exactly the state this unit found it in, at 62 below.
///
/// Only the equality is asserted. An `assert!(CI_LINUX_PASSED_FLOOR <= PLAIN_PASSED)` beside it
/// would be the weaker half of the same fact *and* clippy is right that
/// `assertions_on_constants` deletes it, so it is not written: a guard the compiler removes is
/// worse than no guard, because it looks like one.
#[test]
fn the_linux_floor_is_reachable_and_not_vacuous() {
    assert_eq!(
        CI_LINUX_PASSED_FLOOR, PLAIN_PASSED,
        "the Linux floor must equal the measured count: above it, CI fails on a correct tree; \
         below it, the floor cannot fail and stops noticing tests that are no longer collected"
    );
}

/// Every task row in the plan, by identifier, with its status character (`x`, ` `, `~`, `!`, `>`).
///
/// Three marker shapes coexist in the file and all three are real, so the parser accepts all of
/// them rather than normalising the document to suit itself:
///
/// ```text
/// - [x] **D-1 (blocking) — …**        status before the bold
/// - **[x] P3.7.1** …                 status inside the bold
/// - [~] **P2.7.6 Embedding …**       a phase row, status before the bold
/// ```
///
/// The identifier stops at the first character that cannot be part of it, which is what turns
/// `D-1 (blocking)` into `D-1` and `P3.7.1` into `P3.7.1`.
fn plan_row_statuses(plan: &str) -> std::collections::BTreeMap<String, char> {
    let mut rows = std::collections::BTreeMap::new();
    for line in plan.lines() {
        // Indentation varies: the P2.7.3 sub-items are nested under their phase row as
        // `  - [x] **Item 1, composition.**` and are real rows with real statuses.
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix("- ") else {
            continue;
        };
        let rest = rest.strip_prefix("**").unwrap_or(rest);
        let mut chars = rest.chars();
        if chars.next() != Some('[') {
            continue;
        }
        let Some(status @ ('x' | ' ' | '~' | '!' | '>')) = chars.next() else {
            continue;
        };
        if chars.next() != Some(']') {
            continue;
        }
        // Two further shapes: `- [x] **D-1 …**` closes its bold before the id, and
        // `- **[x] P3.7.1** …` opens it before the marker. Strip either decoration before
        // reading the id.
        let tail = chars.as_str().trim_start_matches(['*', ' ']);
        let identifier: String = tail
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '.')
            .collect();
        // A row's identifier always carries a digit (`H0.1`, `P3.7.1`, `D-1b`, `S4.2c`). The
        // exceptions in the file are prose sub-items -- `- [x] **Item 1, composition.**`,
        // `- [x] **Update …**` -- whose first token is a word, so requiring a digit excludes them
        // without inventing a second shape rule. They are never addressed by identifier anyway.
        if identifier.chars().any(|c| c.is_ascii_digit()) {
            rows.insert(identifier, status);
        }
    }
    rows
}

/// The row the prompt tells an iteration to work, from `<id> is the row you work now`.
///
/// `None` means the prompt makes no such claim — which is only honest when the phase has nothing
/// left, and the test below checks that second half. Returns `None` rather than panicking when
/// the sentence is absent so the caller can tell "no claim" from "a claim it could not read".
///
/// The id is the last token before the marker that carries a digit, which is the shape every row
/// identifier has (`D-6`, `P3.8.1`, `S4.2c`). Matching a `D-` prefix only would go blind the first
/// time this prompt scopes a different phase, which is a guard silently checking nothing.
fn prompt_current_row(prompt: &str) -> Option<String> {
    let marker = "is the row you work now";
    let at = prompt.find(marker)?;
    let before = &prompt[..at];
    let last = before
        .split(|c: char| c.is_whitespace() || c == '*' || c == '`' || c == '(' || c == ',')
        .map(|token| {
            token.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '.')
        })
        .filter(|token| {
            token.starts_with(|c: char| c.is_ascii_alphabetic())
                && token.chars().any(|c| c.is_ascii_digit())
        })
        .next_back()?;
    Some(last.to_string())
}

/// The completion count the prompt states for a row family, from `` <n> `[x]` ``.
///
/// Accepts a numeral or an English word, because the file states it as `thirteen` today and a
/// later edit may state `15`. Returning `None` for an unreadable claim is deliberate: the test
/// asserts the claim was found, so a reworded prompt fails loudly instead of the guard silently
/// checking nothing (the "shape of its own reading" vacuity).
///
/// `family` scopes the search to the sentence that names it, as `` `S`-tasks ``. That is the exact
/// phrase the claim uses, so a marker describing a *different* family cannot satisfy this one --
/// otherwise a correct count elsewhere in the file would mask a wrong count here.
fn stated_completion_count(prompt: &str, family: &str) -> Option<usize> {
    let scoped = format!("`{family}`-tasks");
    for (at, _) in prompt.match_indices("`[x]`") {
        // Scope to the line, which is the unit that names a family. A paragraph boundary is wrong
        // here because `(**complete** (thirteen `[x]`))` puts a `**` *between* the family name and
        // its count, which would cut the name off and make the claim unreadable.
        let start = prompt[..at].rfind('\n').map_or(0, |i| i + 1);
        let sentence = &prompt[start..at];
        if !sentence.contains(&scoped) {
            continue;
        }
        // The count is the last token before the marker: `… (15 `[x]`)` or `… (thirteen `[x]`)`.
        // A trailing-space trim is not enough -- `(15 ` puts a space between the number and the
        // marker -- so the token is trimmed of punctuation and read as a numeral *or* a word.
        let token = sentence
            .split_whitespace()
            .next_back()
            .map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric()))
            .unwrap_or_default();
        if let Some(n) = token.parse::<usize>().ok().or_else(|| english_count(token)) {
            return Some(n);
        }
    }
    None
}

/// English number words the prompt may use for a count under thirty.
fn english_count(word: &str) -> Option<usize> {
    let table = [
        ("zero", 0),
        ("one", 1),
        ("two", 2),
        ("three", 3),
        ("four", 4),
        ("five", 5),
        ("six", 6),
        ("seven", 7),
        ("eight", 8),
        ("nine", 9),
        ("ten", 10),
        ("eleven", 11),
        ("twelve", 12),
        ("thirteen", 13),
        ("fourteen", 14),
        ("fifteen", 15),
        ("sixteen", 16),
        ("seventeen", 17),
        ("eighteen", 18),
        ("nineteen", 19),
        ("twenty", 20),
    ];
    table
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(word))
        .map(|(_, value)| *value)
}

/// **`PROMPT.md` is injected verbatim as every iteration's instruction, so a status it states
/// must be the status the plan holds.**
///
/// The defect this closes, measured 2026-12-15: `scripts/ralph/run-iteration.sh` reads this file
/// and posts it as the conversation's `initial_message`, and it said *"`P3.7d` is the phase you
/// work now … **D-6 is the row you work now (blocking), then D-7**"* — while the plan marks both
/// `[x]`. It also said the `S`-tasks were complete with *"thirteen `[x]`"*, and the plan holds
/// fifteen. The counts guard beside this one checked the prompt's **gate numbers** and nothing
/// else, so its task pointers could rot for as long as the counts happened to be right.
///
/// That is the L-1…L-5 defect class with a sharper consequence than a stale count: a stale count
/// tells a correct run it is a count change; a stale *task pointer* tells an iteration to redo
/// closed work, and the file it is obeying is the one it cannot choose to distrust.
///
/// Three properties, and the third is what stops the guard being silenced by deletion:
///
/// 1. If the prompt names a row as `the row you work now`, the plan must hold it as `[ ]`.
/// 2. If it names none, the phase must genuinely have no `[ ]` row left — so removing the
///    sentence is only honest once the work is done.
/// 3. The `S`-task completion count it states must equal the plan's count.
///
/// A fourth property was added in iteration 71, for a claim of a different kind: the prompt and
/// the P3.6a design doc both said, in the present tense, that `EditorPane` "still renders eight
/// always-mounted fieldsets" and that the page "begins ~470 px down at 200% zoom". P3.7 moved all
/// eight surfaces into the panel host; the component renders no `<fieldset>`, and
/// `src/App.page-displacement.test.tsx` pins the page to two chrome bands. A stale count tells a
/// correct run it is a count change; a stale *defect* tells an iteration that closed work is
/// outstanding and names the wrong pane to protect. The fourth property asserts the tree first
/// (so a real reappearance is reported as a defect, not as a grep mismatch), then the two files'
/// absence of the claim, then that the finding it explains still survives.
///
/// Mutation (in `PROMPT.md`, the file this reads): restoring *"D-6 is the row you work now"* must
/// fail property 1, because `D-6` is `[x]`; restoring the fieldset claim must fail property 4.
#[test]
fn the_prompt_does_not_order_work_the_plan_has_closed() {
    let plan = read("scripts/ralph/IMPLEMENTATION_PLAN.md");
    let prompt = read("scripts/ralph/PROMPT.md");
    let rows = plan_row_statuses(&plan);

    // The parser found the whole document, not a corner of it: a scan that matched one of the
    // three marker shapes would still look plausible on a spot check. These four rows are one per
    // shape and span the file's top-to-bottom range, so a truncated read loses at least one.
    for (id, expected) in [
        ("H0.1", 'x'),
        ("P3.7.1", 'x'),
        ("D-7", 'x'),
        ("P3.8.2", 'x'),
        ("P3.8.3", 'x'),
        ("P3.8.4", 'x'),
        ("P3.8.6", 'x'),
    ] {
        assert_eq!(
            rows.get(id),
            Some(&expected),
            "the plan-row parser did not find `{id}` as `[{expected}]`; it is reading one marker \
             shape out of the three the file uses, so any status it reports below is untrustworthy"
        );
    }

    match prompt_current_row(&prompt) {
        Some(current) => {
            let status = *rows.get(&current).unwrap_or_else(|| {
                panic!(
                    "`scripts/ralph/PROMPT.md` names `{current}` as the row an iteration works, \
                     but the plan has no such row. A prompt pointing at a row that does not exist \
                     sends every iteration hunting for it."
                )
            });
            assert_eq!(
                status, ' ',
                "`scripts/ralph/PROMPT.md` says `{current}` is `the row you work now`, but \
                 `IMPLEMENTATION_PLAN.md` marks it `[{status}]`. Only `[ ]` is startable: `[x]` \
                 is done, `[~]` awaits a human installer hand-test, and `[!]` needs a ruling. An \
                 iteration obeying this file would redo work the plan has closed."
            );
        }
        None => {
            // No claim is only honest when the phase is genuinely out of work. The P3.7d section
            // is the one this prompt scopes; if a row there is still open, the prompt must name it.
            let section = plan
                .split("## P3.7d —")
                .nth(1)
                .and_then(|rest| rest.split("## P3.8 —").next())
                .expect("the plan must still carry its P3.7d section");
            let open: Vec<String> = section
                .lines()
                .filter_map(|line| {
                    let rest = line.trim_start().strip_prefix("- ")?;
                    let rest = rest.strip_prefix("**").unwrap_or(rest);
                    let id: String = rest
                        .strip_prefix("[ ]")?
                        .trim_start_matches(['*', ' '])
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '.')
                        .collect();
                    (!id.is_empty()).then_some(id)
                })
                .collect();
            assert!(
                open.is_empty(),
                "`scripts/ralph/PROMPT.md` names no row as `the row you work now`, but the P3.7d \
                 section still has open row(s) {open:?}. Dropping the sentence is only honest \
                 once nothing is left to start — otherwise the guard is silenced by deletion \
                 rather than satisfied."
            );
        }
    }

    let plan_s_complete = rows
        .iter()
        .filter(|(id, status)| id.starts_with('S') && **status == 'x')
        .count();
    let stated = stated_completion_count(&prompt, "S").expect(
        "`scripts/ralph/PROMPT.md` must state the completed `S`-row count as `<n>` immediately \
         before `` `[x]` `` (a numeral or an English word). It could not be read, so this guard \
         would otherwise be checking nothing.",
    );
    assert_eq!(
        stated, plan_s_complete,
        "`scripts/ralph/PROMPT.md` states {stated} completed `S`-rows; the plan holds \
         {plan_s_complete}. The prompt is every iteration's instruction, so a count it cannot \
         check is a fact an iteration will believe."
    );

    // The prompt also states a fact about the **tree**, in the present tense, and that fact is
    // false: that `EditorPane` "still renders eight always-mounted fieldsets — 1,342 lines across
    // four components — above the viewer", so the page "begins ~470 px down at 200% zoom".
    // P3.7 moved all eight settings surfaces into the panel host. `EditorPane.tsx` renders no
    // `<fieldset>` at all, and `src/App.page-displacement.test.tsx` pins the page to two chrome
    // bands. This is not a stale count, which tells a correct run it is a count change; it is a
    // stale *defect*, which tells an iteration that closed work is outstanding and names the
    // wrong pane to protect. Same class as L-1…L-6, one claim further.
    //
    // The tree is asserted first so the guard reports a real reappearance of the defect as a
    // defect, not as "the prompt disagrees with a grep". The negative assertions are paired with
    // a positive one, because deleting the paragraph would otherwise satisfy them while removing
    // the reason P3.7 existed — the deletion-silencing vacuity L-6 had to close.
    let editor_pane = read("src/components/EditorPane.tsx");
    assert!(
        !editor_pane.contains("<fieldset"),
        "`src/components/EditorPane.tsx` renders a `<fieldset>` again. P3.7 moved every settings \
         surface into the panel host and `src/App.page-displacement.test.tsx` pins the page to two \
         chrome bands; a fieldset back in the pane is that row's defect returning. Fix the pane \
         first, then correct the prompt to match -- never correct the prompt to match the pane."
    );
    let design = read("docs/P3.6a-UX-ARCHITECTURE-DESIGN.md");
    for (file, text, stale) in [
        (
            "scripts/ralph/PROMPT.md",
            prompt.as_str(),
            "still renders eight always-mounted fieldsets",
        ),
        (
            "docs/P3.6a-UX-ARCHITECTURE-DESIGN.md",
            design.as_str(),
            "still renders eight fieldsets",
        ),
    ] {
        assert!(
            !text.contains(stale),
            "{file} says `EditorPane` `{stale}`, but the component holds none: P3.7 moved the \
             eight settings surfaces into the panel host. A present-tense claim that the stack \
             still stands tells an iteration its work is unfinished and the pane is un-converted."
        );
        // The reason must survive the correction: removing the claim by removing the paragraph
        // would leave a later iteration without the finding that made P3.7 a phase.
        assert!(
            text.contains("A card that scrolls is not a launcher"),
            "{file} no longer carries the finding `A card that scrolls is not a launcher`. \
             Correcting the outdated defect must not delete the reason P3.7 exists; a guard \
             silenced by deletion checks nothing."
        );
    }
    // The prompt is the injected instruction, so its replacement must be *specific*: it names the
    // mounted test that now pins the absence, rather than merely dropping the false sentence.
    assert!(
        prompt.contains("App.page-displacement.test.tsx"),
        "`scripts/ralph/PROMPT.md` drops the claim that the eight fieldsets still stand but does \
         not say what replaced it. Name `src/App.page-displacement.test.tsx`, the mounted guard \
         that pins the page to two chrome bands, so the correction points at the measurement \
         rather than leaving a silence."
    );
}

/// The K20 "One hypothesis, checked and dead" paragraph, whitespace-collapsed.
///
/// Sliced between its own opening bold marker and the next paragraph, so the guard reads exactly
/// the claim it names rather than the whole file — a `contains` over `AGENTS.md` would be satisfied
/// by the same words in the standing rules above, which is how the two vacuous guards this file's
/// header records passed. Returns `None` when the paragraph is gone, so deletion fails as a lost
/// measurement rather than an agreement.
fn k20_hypothesis_paragraph(text: &str) -> Option<String> {
    let start = text.find("**One hypothesis, checked and dead.**")?;
    let rest = &text[start..];
    let end = rest.find("**Still non-blocking")?;
    Some(collapse_ws(&rest[..end]))
}

/// The whole `## Known open defect` section of `AGENTS.md`, whitespace-collapsed.
///
/// Wider than [`k20_hypothesis_paragraph`] on purpose. The claim this section must not make
/// ("the other 18 test binaries … finished") sat in a *different* paragraph from the hypothesis,
/// so a guard scoped to that paragraph read `None` and passed without reading the sentence at all.
/// Slicing the section means a re-added count is caught wherever in the section it lands.
fn k20_section(text: &str) -> Option<String> {
    let start = text.find("## Known open defect: the Windows suite crashes intermittently")?;
    let rest = &text[start..];
    let end = rest.find("## Recorded intermittent:")?;
    Some(collapse_ws(&rest[..end]))
}

/// The count `AGENTS.md` gives for the tests the Linux job skips and the Windows job runs.
///
/// Reads the bounded slot between `` `--include-ignored` running `` and ` tests the Linux job
/// skips`, strips a leading article, and returns the first whitespace-delimited token — a numeral,
/// or a `~`-prefixed estimate left *with* its tilde so an estimate is visible as an estimate rather
/// than silently accepted as a measurement. A number elsewhere in the paragraph cannot satisfy it.
/// The input must be whitespace-collapsed, because the sentence wraps across lines in the source;
/// returns `None` when either anchor is gone, so silence fails rather than agreeing.
fn agents_unrun_count(text: &str) -> Option<String> {
    let marker = "`--include-ignored` running ";
    let start = text.find(marker)? + marker.len();
    let rest = &text[start..];
    let end = rest.find(" tests the Linux job skips")?;
    let slot = rest[..end].trim();
    let slot = slot.strip_prefix("the ").unwrap_or(slot);
    slot.split_whitespace().next().map(str::to_string)
}

/// The number of *other* test binaries a paragraph claims ran to completion, if it claims one.
///
/// The defect shape is `the other 18 test binaries in the same process-tree run finished`. It is
/// unsupportable at the commit the K20 row names: `cargo test` exits after the first test
/// executable fails unless `--no-fail-fast` is passed, and neither workflow passes it, so the
/// binaries cargo had not yet reached never ran at all. A run that names one binary that died
/// therefore cannot count the rest.
///
/// Reads a numeral (or an English number word) in the four tokens before `binaries`, and requires
/// `finished` or `passed` within the following sixteen words, so a bare mention of test binaries
/// is not mistaken for the claim. Returns `None` when the paragraph makes no such claim — which is
/// what the corrected prose does, in either direction. The input must be whitespace-collapsed.
fn other_binaries_finished_claim(text: &str) -> Option<usize> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let strip = |word: &str| -> String {
        word.trim_matches(|c: char| !c.is_ascii_alphanumeric())
            .to_string()
    };
    for (index, word) in words.iter().enumerate() {
        if strip(word) != "binaries" {
            continue;
        }
        let count = words[index.saturating_sub(4)..index]
            .iter()
            .find_map(|candidate| {
                let token = strip(candidate);
                token
                    .parse::<usize>()
                    .ok()
                    .or_else(|| english_count(&token))
            });
        let Some(count) = count else { continue };
        let finished = words[index..]
            .iter()
            .take(16)
            .any(|candidate| matches!(strip(candidate).as_str(), "finished" | "passed"));
        if finished {
            return Some(count);
        }
    }
    None
}

/// Whether a workflow passes `--no-fail-fast` to `cargo test`.
///
/// YAML comment lines are dropped first. `ci.yml` mentions the flag inside a measurement comment,
/// and a bare `contains` over the file would read that mention as an invocation — the "shape of
/// its own reading" trap this file's header records. Continuation lines (a trailing `\`) are
/// joined so a flag on the next line is still seen. Inline trailing comments are deliberately not
/// stripped: a false negative here would let the K20 premise change unnoticed, and the trade is
/// documented rather than silent.
fn cargo_test_passes_no_fail_fast(text: &str) -> bool {
    let mut commands: Vec<String> = Vec::new();
    let mut pending = String::new();
    for line in text.lines() {
        if line.trim_start().starts_with('#') {
            continue;
        }
        let trimmed = line.trim_end();
        let continued = trimmed.ends_with('\\');
        let part = trimmed.strip_suffix('\\').unwrap_or(trimmed);
        if !pending.is_empty() {
            pending.push(' ');
        }
        pending.push_str(part);
        if continued {
            continue;
        }
        commands.push(std::mem::take(&mut pending));
    }
    if !pending.is_empty() {
        commands.push(pending);
    }
    commands
        .iter()
        .any(|command| command.contains("cargo test") && command.contains("--no-fail-fast"))
}

/// Holds `AGENTS.md`'s K20 "one hypothesis" paragraph to the tree it claims to describe.
///
/// That paragraph is how the second-`Pdfium` hypothesis stays *checked* rather than assumed, and
/// it was already wrong twice. It said the crashing binary's "one render (`…:1260`) goes through
/// `RenderService::new()`", but `textedit_gates.rs` also calls `PdfProvider::render_page_at`
/// directly at `:596` — a second render path, and the one that does *not* pass through
/// `RenderService` at all. The "one render" claim therefore understated the surface an iteration
/// would have to check before ruling the hypothesis out, in the paragraph whose whole purpose is
/// to bound that surface.
///
/// It also estimated the Windows-only delta at "~90 tests"; the ignored pin has been 127 since
/// D22 (2026-12-11), so the estimate understated the pool by 37 and, being an estimate, could
/// drift again without a single test noticing. Same defect class as L-1…L-10: a rule file stating
/// a fact the source denies. Line addresses are rejected too — they are the part that drifts,
/// which is why L-8 removed them from the companion list.
#[test]
fn the_k20_paragraph_matches_the_crash_it_describes() {
    let textedit = read("src-tauri/tests/textedit_gates.rs");
    // Tree first. The precondition is asserted, not just used: a renamed or removed direct call
    // must fail here loudly rather than letting the prose assertions below pass by default.
    assert_eq!(
        textedit.matches("PdfProvider::render_page_at").count(),
        1,
        "precondition: `textedit_gates.rs` reaches PDFium directly once through \
         `PdfProvider::render_page_at`. If that moved, re-read the K20 paragraph against the tree \
         before editing either -- the paragraph's claim is about this call."
    );
    assert!(
        textedit.contains("RenderService::new()"),
        "precondition: `textedit_gates.rs` also builds a `RenderService`, the second render path \
         the paragraph must name"
    );

    let agents = read("AGENTS.md");
    let paragraph = k20_hypothesis_paragraph(&agents).expect(
        "AGENTS.md no longer carries the K20 `**One hypothesis, checked and dead.**` paragraph. It \
         is how the second-`Pdfium` hypothesis stays checked rather than assumed; deleting it to \
         quiet this guard leaves the hypothesis unmeasured.",
    );

    assert!(
        !paragraph.contains("its one render"),
        "AGENTS.md's K20 paragraph says `textedit_gates` has `its one render`, but the binary has \
         two render paths: `PdfProvider::render_page_at` directly, and `RenderService::new()`'s \
         provider entry points. The sentence understates the surface, in the paragraph whose \
         job is to bound it."
    );
    assert!(
        paragraph.contains("PdfProvider::render_page_at"),
        "AGENTS.md's K20 paragraph must name the direct `PdfProvider::render_page_at` call in \
         `textedit_gates.rs`. It is the render that does *not* go through `RenderService`, so a \
         paragraph that omits it describes a binary the tree does not have."
    );
    assert!(
        paragraph.contains("RenderService::new()"),
        "AGENTS.md's K20 paragraph must keep naming the `RenderService::new()` path beside the \
         direct call; both reach the gate, and the correction is to say *both*, not to swap one \
         understated claim for another."
    );
    // The finding must survive the correction -- deleting the paragraph would otherwise satisfy
    // the negative assertion above while removing the reason the hypothesis was checked.
    for anchor in ["textedit_gates", "second `Pdfium`"] {
        assert!(
            paragraph.contains(anchor),
            "AGENTS.md's K20 paragraph no longer carries `{anchor}`. Correcting a wrong number \
             must not delete the finding; a guard silenced by deletion checks nothing."
        );
    }

    // The count is the pinned ignored count, stated exactly. A `~`-prefixed estimate is what
    // drifted to 90 and stayed there while the pin moved to 127; an equality with the pin cannot
    // drift silently.
    let collapsed = collapse_ws(&agents);
    let stated = agents_unrun_count(&collapsed).unwrap_or_else(|| {
        panic!(
            "AGENTS.md's Windows-vs-Linux sentence (`…`--include-ignored` running N tests that the \
             Linux job never runs`) could not be read. It is the only place the paragraph says how \
             much of the suite only the Windows job exercises; silence is a lost measurement."
        )
    });
    assert_eq!(
        stated,
        PLAIN_IGNORED.to_string(),
        "AGENTS.md says the Windows job runs `{stated}` tests that the Linux job never runs, but \
         the pinned ignored count is {PLAIN_IGNORED}. The `~90` it carried was the pin at \
         `3d22f5d` and stopped being true at D22; an estimate in the rule file drifts with nothing \
         red. State the pinned count."
    );

    // Parser coverage, defect samples included. `agents_unrun_count` must surface a `~` verbatim
    // (so the guard above can reject it as an estimate) and must not read a number from a
    // neighbouring sentence; `k20_hypothesis_paragraph` must return `None` when the paragraph is
    // absent rather than an empty agreement.
    assert_eq!(
        agents_unrun_count(
            "x `--include-ignored` running ~90 tests the Linux job skips y"
        )
        .as_deref(),
        Some("~90"),
        "the count parser must keep the `~`, otherwise a re-introduced estimate reads as a measurement"
    );
    assert_eq!(
        agents_unrun_count("x `--include-ignored` running the 127 tests the Linux job skips")
            .as_deref(),
        Some("127"),
        "the parser must skip a leading article and read the numeral that follows it"
    );
    assert_eq!(
        agents_unrun_count("no such sentence here"),
        None,
        "a missing sentence must be `None`, so silence cannot pass as agreement"
    );
    assert!(k20_hypothesis_paragraph("no such paragraph").is_none());
}

/// **The K20 paragraph cannot count the binaries that "finished" beside the one that died.**
///
/// Measured 2026-12-15 against the commit the third reproduction names (`27138bc`). The paragraph
/// said only *this* binary died "while the other 18 test binaries in the same process-tree run
/// finished". Both halves are denied by the tree:
///
/// * The commit carries **49** test executables directly under `src-tauri/tests/` (plus
///   `tests/support/`, which is a module directory and not a target), so the other count is 48.
///   Eighteen is the number of *test files* at `3942c8c` — the **first** reproduction's commit, not
///   this one. The number belonged to a different row of the same table.
/// * Neither `ci.yml` nor `release-windows.yml` passes `--no-fail-fast`, and `cargo test` "will exit
///   after the first executable fails" without it. A binary that aborts fails its executable, so
///   cargo stops: the targets it had not reached never ran. Whatever the log shows, the paragraph
///   cannot say the rest *finished*, because most of them were never started.
///
/// This is the L-1…L-12 class again — an instruction carrier stating a fact the tree denies — and
/// it is worse than a stale count, because the sentence is offered as evidence that the fault is
/// *per-binary*. A reader who accepts it narrows the search to one file on a reading of the log
/// that the run cannot support.
///
/// The premise is read from the workflows rather than asserted, so adding `--no-fail-fast` (which
/// would make a "the others finished" claim supportable) fails here and asks for the paragraph to
/// be re-read, instead of leaving a guard that outlived the reason for its wording.
#[test]
fn the_k20_paragraph_does_not_count_binaries_the_run_never_reached() {
    // Tree first: the mechanism the paragraph's correction must name. If a workflow starts
    // passing `--no-fail-fast`, a count of surviving binaries becomes readable from the log and
    // this paragraph is allowed to say so again.
    for workflow in [
        ".github/workflows/ci.yml",
        ".github/workflows/release-windows.yml",
    ] {
        let text = read(workflow);
        // Precondition on the parser, not on the tree: the file must actually invoke `cargo test`,
        // otherwise "it does not pass --no-fail-fast" would be true of a file that tests nothing.
        assert!(
            text.lines()
                .any(|line| line.trim_start().starts_with("run:"))
                && collapse_ws(&text).contains("cargo test"),
            "precondition: {workflow} must invoke `cargo test`; a workflow that runs no tests \
             cannot be evidence either way"
        );
        assert!(
            !cargo_test_passes_no_fail_fast(&text),
            "{workflow} now passes `--no-fail-fast` to `cargo test`. That changes the premise of \
             AGENTS.md's K20 paragraph: with the flag, cargo reaches every test executable after \
             one fails, so a count of binaries that survived beside the crashed one becomes \
             readable from the log. Re-read the paragraph against the run before relaxing this."
        );
    }

    let agents = read("AGENTS.md");
    let section = k20_section(&agents).expect(
        "AGENTS.md no longer carries the `## Known open defect: the Windows suite crashes \
         intermittently` section. It is where the crash reproductions and the second-`Pdfium` \
         hypothesis are recorded; deleting it to quiet this guard leaves both unmeasured.",
    );
    // The preconditions are asserted, not used: if the sentence moved out of this section the
    // negative assertion below would pass by not reading it, which is how the first draft of this
    // guard failed. Anchors on both paragraphs the claim touched.
    assert!(
        section.contains("What the third reproduction adds"),
        "precondition: the K20 section must still carry the third-reproduction paragraph; this \
         guard reads the whole section, and a re-sliced section that no longer contains it would \
         make the negative assertion vacuous"
    );

    assert_eq!(
        other_binaries_finished_claim(&section),
        None,
        "the K20 section claims a number of *other* test binaries finished beside the one that \
         died. It cannot: neither workflow passes `--no-fail-fast`, so `cargo test` exits after \
         the first failing executable and the targets it had not reached never ran. The sentence \
         is also offered as evidence the fault is per-binary, so a reader narrows the search on a \
         reading the log does not support. State the mechanism instead of a count."
    );

    // The correction must keep the mechanism, otherwise deleting the sentence would satisfy the
    // negative assertion above while removing the reason it was wrong. `49 test executables` is the
    // measured count at `27138bc` (top-level files under `src-tauri/tests/`; `support/` is a module
    // directory, not a target), and the flag is what makes any "the rest finished" claim
    // unsupportable. Both are asserted so neither can be quietly dropped.
    for anchor in ["49 test executables", "--no-fail-fast"] {
        assert!(
            section.contains(anchor),
            "AGENTS.md's K20 section no longer carries `{anchor}`. The correction is to say why the \
             others cannot be counted — the commit carries 49 test executables, and cargo stops at \
             the first failing executable unless `--no-fail-fast` is passed, which these workflows \
             do not pass — not to delete the sentence and leave the reasoning unstated."
        );
    }

    // Parser coverage, defect samples included. The defect shape must be *found* (so the guard
    // above can reject it), the corrected prose must read as *no claim*, and a bare mention of
    // binaries must not be mistaken for the claim.
    assert_eq!(
        other_binaries_finished_claim(
            "only this binary died while the other 18 test binaries in the same \
             process-tree run finished"
        ),
        Some(18),
        "the sample is the sentence this guard exists to reject; a parser that misses it makes the \
         assertion above vacuous"
    );
    assert_eq!(
        other_binaries_finished_claim(
            "only this binary died; because `cargo test` stops after the first failing executable, \
             the test binaries after it never ran"
        ),
        None,
        "the corrected prose makes no count claim, so the parser must return `None` for it"
    );
    assert_eq!(
        other_binaries_finished_claim("there are 49 test binaries in this commit"),
        None,
        "a bare mention of binaries is not a claim that a number of them finished"
    );
    assert_eq!(
        other_binaries_finished_claim("the other eighteen test binaries finished"),
        Some(18),
        "a word numeral must read the same as a digit one; the sentence states eighteen either way, \
         and a parser that only reads digits would let the same claim back in spelled out"
    );

    // Workflow-parser coverage in both directions, with the shapes these files actually carry.
    assert!(
        !cargo_test_passes_no_fail_fast("        run: cargo test\n"),
        "a plain `cargo test` does not pass the flag"
    );
    assert!(
        cargo_test_passes_no_fail_fast(
            "        run: cargo test -- --include-ignored --no-fail-fast\n"
        ),
        "an inline invocation with the flag must be seen"
    );
    assert!(
        cargo_test_passes_no_fail_fast(
            "        run: |\n          cargo test \\\n            --no-fail-fast\n"
        ),
        "a flag on a continuation line must be seen, or a real change reads as unchanged"
    );
    assert!(
        !cargo_test_passes_no_fail_fast(
            "          # Measured with `cargo test --no-fail-fast` on Linux\n          run: cargo test\n"
        ),
        "a YAML comment mentioning the flag is not an invocation; this is the shape `ci.yml` \
         carries, and reading it as a call would make the premise check vacuous"
    );
}

/// Collapse all runs of whitespace to one space, so a sentence wrapped across lines in Markdown
/// compares equal to the same sentence on one line. Both the docs and `PROMPT.md` wrap at ~90
/// columns, so a bare `contains` of a multi-line quotation fails for a layout reason rather than a
/// wording one — a guard that tests the shape of its own reading.
fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The literal assigned to `pub const VISUAL_SIGNATURE_LABEL: &str = "…"`, with `\u{…}` escapes
/// decoded. Returns `None` if the constant or its literal cannot be found, so the caller can fail
/// loudly instead of comparing against an empty string.
fn visual_signature_label_constant(source: &str) -> Option<String> {
    let at = source.find("pub const VISUAL_SIGNATURE_LABEL")?;
    let rest = &source[at..];
    let open = rest.find('"')?;
    let body = &rest[open + 1..];
    let mut out = String::new();
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'u' => {
                    // `\u{2014}`
                    let mut hex = String::new();
                    for c in chars.by_ref() {
                        match c {
                            '{' => continue,
                            '}' => break,
                            _ => hex.push(c),
                        }
                    }
                    let code = u32::from_str_radix(&hex, 16).ok()?;
                    out.push(char::from_u32(code)?);
                }
                'n' => out.push('\n'),
                't' => out.push('\t'),
                other => out.push(other),
            },
            other => out.push(other),
        }
    }
    None
}

/// **The Fill & Sign label that the loop's own instruction files quote must be the one the tree
/// writes.**
///
/// The defect this closes, measured 2026-12-15: `scripts/ralph/PROMPT.md` (injected verbatim as
/// every iteration's instruction), `docs/P3.6a-UX-ARCHITECTURE-DESIGN.md` and this plan's own P3.6
/// notes all told an iteration *"our label stays 'Visual signature — no cryptographic signature
/// weight.'"* — a paraphrase. `VISUAL_SIGNATURE_LABEL` in `src-tauri/src/editor/export.rs`, whose
/// wording Q3 approved **verbatim** (D-N2), reads *"Visual signature — no cryptographic weight.
/// This is not a digital signature."* The prompt was therefore ordering each iteration to protect
/// a sentence the product does not ship, and a hand test reading only the prompt would look for
/// the wrong words on the page.
///
/// This is the L-1…L-8 class one claim further: not a stale *count*, not a stale *defect*, not a
/// stale *file set*, but a stale *quotation of user-facing copy* — the one string Q3 says may not
/// be paraphrased. The tree is asserted first, so a genuine change to the constant is reported as
/// a change to the constant (and must be re-ruled), not as three documents disagreeing with a grep.
#[test]
fn the_loop_instruction_carriers_quote_the_approved_signature_label() {
    // The approved sentence, typed out here rather than read from the constant: an equality
    // between the constant and itself passes for any string, which is exactly the drift Q3's
    // "verbatim" ruling exists to prevent (`the_label_wording_is_the_one_that_was_approved` in
    // `export.rs` reasons the same way).
    const APPROVED: &str =
        "Visual signature \u{2014} no cryptographic weight. This is not a digital signature.";
    // The paraphrase the carriers actually shipped. Its distinguishing token is the *second*
    // "signature" that Q3's wording does not contain, so a whole-file `contains` of either half
    // cannot accidentally satisfy the other.
    const PARAPHRASE: &str = "no cryptographic signature weight";

    let export = read("src-tauri/src/editor/export.rs");
    let constant = visual_signature_label_constant(&export).unwrap_or_else(|| {
        panic!(
            "could not read the literal assigned to `pub const VISUAL_SIGNATURE_LABEL` in \
             `src-tauri/src/editor/export.rs`. The parser is broken or the constant was renamed; \
             either way this guard would otherwise be comparing against nothing."
        )
    });
    assert_eq!(
        constant, APPROVED,
        "the shipped label changed. Q3 approved its wording verbatim (D-N2), so a new sentence is \
         a new ruling, not a documentation edit. Update the carriers *and* the ruling together."
    );

    for file in [
        "scripts/ralph/PROMPT.md",
        "docs/P3.6a-UX-ARCHITECTURE-DESIGN.md",
        "scripts/ralph/IMPLEMENTATION_PLAN.md",
    ] {
        let raw = read(file);
        let text = collapse_ws(&raw);
        assert!(
            text.contains(APPROVED),
            "{file} does not quote the approved Fill & Sign label verbatim:\n  approved: \
             {APPROVED}\nThe tree ships that sentence, Q3 approved it word for word, and this file \
             is what the next iteration (or a hand test) reads. Quote it exactly."
        );
        assert!(
            !text.contains(PARAPHRASE),
            "{file} still carries the paraphrase `{PARAPHRASE}` beside or instead of the approved \
             sentence. It differs from the shipped wording by an extra 'signature' and by dropping \
             the second sentence; leaving it in place tells a reader to look for words the page \
             does not carry."
        );
    }
}

/// The three parsers above, fed hand-written samples so a broken one fails here rather than
/// returning a plausible answer.
///
/// Each sample carries the *defect* shape beside the correct one: a row the parser must find and a
/// lookalike it must not, a prompt sentence naming a closed row and one naming an open row, and a
/// count stated as a word and as a numeral. Without the pairs, a parser that ignored its input
/// entirely would still pass every assertion in the test above by returning the real file's
/// contents.
#[test]
fn the_plan_and_prompt_parsers_read_the_shapes_they_are_given() {
    // All three marker shapes, plus lookalikes that are not rows: a `- [x]` inside fenced code
    // (the doc guard's own examples) and a `- [x]` with no identifier.
    let sample = "# T\n\
                  - [x] **D-1 (blocking) — closed.**\n\
                  - **[x] P3.7.1** inside the bold.\n\
                  - [~] **P2.7.6 Embedding** awaiting a human.\n\
                  - [ ] **P3.8.1** open.\n\
                  - [ ] no identifier here\n\
                  prose with [x] in it\n";
    let rows = plan_row_statuses(sample);
    assert_eq!(rows.get("D-1"), Some(&'x'));
    assert_eq!(rows.get("P3.7.1"), Some(&'x'));
    assert_eq!(rows.get("P2.7.6"), Some(&'~'));
    assert_eq!(rows.get("P3.8.1"), Some(&' '));
    assert_eq!(
        rows.len(),
        4,
        "prose and identifier-less bullets are not rows"
    );

    // A prompt naming a closed row must be readable as that row -- and a prompt naming an open one
    // must read as that one, so the test above can tell the two apart.
    assert_eq!(
        prompt_current_row("**D-6 is the row you work now (blocking), then D-7.**"),
        Some("D-6".to_string())
    );
    assert_eq!(
        prompt_current_row("`P3.8.1` is the row you work now."),
        Some("P3.8.1".to_string())
    );
    assert_eq!(prompt_current_row("nothing is startable"), None);

    // The count reads a word and a numeral, and only from a sentence naming its own family.
    assert_eq!(
        stated_completion_count("the `S`-tasks are **complete** (thirteen `[x]`).", "S"),
        Some(13)
    );
    assert_eq!(
        stated_completion_count("the `S`-tasks are complete (15 `[x]`).", "S"),
        Some(15)
    );
    assert_eq!(
        stated_completion_count(
            "`D`-rows are done (7 `[x]`), and the `S`-tasks are complete (15 `[x]`).",
            "S"
        ),
        Some(15),
        "a count that describes another family must not satisfy this one"
    );
    assert_eq!(
        stated_completion_count("no count is stated here", "S"),
        None
    );

    // The label-constant parser: it must decode `\u{2014}` and stop at the closing quote, and its
    // *defect* shape — a constant whose literal is the paraphrase — must read as that paraphrase,
    // so the equality in the guard above fails on a real difference rather than on a parse miss.
    let approved_src = "/// doc\npub const VISUAL_SIGNATURE_LABEL: &str =\n    \"Visual signature \\u{2014} no cryptographic weight.\";\nfn other() {}";
    assert_eq!(
        visual_signature_label_constant(approved_src).as_deref(),
        Some("Visual signature — no cryptographic weight.")
    );
    let paraphrase_src = "pub const VISUAL_SIGNATURE_LABEL: &str = \"Visual signature — no cryptographic signature weight.\";";
    assert_eq!(
        visual_signature_label_constant(paraphrase_src).as_deref(),
        Some("Visual signature — no cryptographic signature weight."),
        "the parser must return the paraphrase when the constant holds it; a parser that returned \
         the approved sentence regardless would make the guard vacuous"
    );
    assert_eq!(
        visual_signature_label_constant("no constant here"),
        None,
        "a renamed or deleted constant must be `None`, so the guard fails loudly instead of \
         comparing against an empty string"
    );

    // Wrapped Markdown must compare equal to the same sentence on one line.
    assert_eq!(
        collapse_ws(
            "Visual signature — no\ncryptographic weight. This is\nnot a digital signature."
        ),
        "Visual signature — no cryptographic weight. This is not a digital signature."
    );
}

/// The body of `docs/P3-GAP-ANALYSIS.md` §1, whitespace-collapsed.
///
/// §1 is headed "Where the programme stands (verified)" and is the paragraph an iteration reads
/// to orient itself: which phase is next, what the suite counts are, which defects are open. It
/// was written at 1.2.1 and never moved. Slicing only §1 keeps a phrase in the capability matrix
/// (§C/§H) from satisfying a check about the programme's position, and vice versa.
fn gap_analysis_programme_state(text: &str) -> Option<String> {
    let start = text.find("## 1. Where the programme stands")?;
    let rest = &text[start..];
    let end = rest.find("\n## 2.")?;
    Some(collapse_ws(&rest[..end]))
}

/// The number of rows in `AGENTS.md`'s K20 reproduction table: lines inside the
/// `## Known open defect` section that begin with a backticked run id.
///
/// Counted from the raw section, not [`k20_section`] -- that helper collapses all whitespace to one
/// line, after which no line begins with `|` and every count would be zero. Counted from the table
/// itself rather than from its prose, because the prose and the table disagreeing is part of what
/// this guard watches for. Returns `None` when the section or its table is gone, so a deletion
/// fails loudly instead of reading as `0` rows that agree.
fn k20_reproduction_rows(text: &str) -> Option<usize> {
    let start = text.find("## Known open defect: the Windows suite crashes intermittently")?;
    let rest = &text[start..];
    let end = rest.find("## Recorded intermittent:")?;
    let section = &rest[..end];
    let rows = section
        .lines()
        .filter(|line| line.trim_start().starts_with("| `"))
        .count();
    // A table always has a header rule; zero rows means the table was removed and the caller must
    // not read that as agreement.
    if rows == 0 {
        return None;
    }
    Some(rows)
}

/// The reproduction count `docs/P3-GAP-ANALYSIS.md` §1 states, from "N timestamped reproductions".
///
/// Reads the numeral immediately before ` timestamped reproductions` and accepts an English word
/// too, because a later edit may spell it. Returns `None` when the sentence is gone, so a reworded
/// claim fails as an unread claim rather than silently skipping the comparison. The input must be
/// whitespace-collapsed, because the sentence wraps in the source.
fn stated_reproductions(state: &str) -> Option<usize> {
    let at = state.find("timestamped reproduction")?;
    let before = &state[..at];
    let token = before
        .split_whitespace()
        .next_back()
        .map(|word| word.trim_matches(|c: char| !c.is_ascii_alphanumeric()))
        .unwrap_or_default();
    token.parse::<usize>().ok().or_else(|| english_count(token))
}

/// Every frontend test file under `src/`, as `vite.config.ts` collects them (`src/**/*.test.{ts,tsx}`).
fn frontend_test_file_count() -> usize {
    let root = repo_root().join("src");
    let mut count = 0;
    let mut stack = vec![root];
    while let Some(path) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".test.ts") || name.ends_with(".test.tsx"))
            {
                count += 1;
            }
        }
    }
    count
}

/// `docs/P3-GAP-ANALYSIS.md` §1 is the programme-state paragraph, and it must state the programme
/// the tree shows.
///
/// ## The defect this closes
///
/// At `c2d39bd` the section still read as though the tree were at **1.2.1**. Each of these was
/// false there and is asserted below:
///
/// * "no code is written for" **P3.3 forms** — `editor/forms.rs` is 2,460 lines with three
///   registered commands (`list_form_fields`, `fill_form_field`, `save_form_fields`), shipped in
///   1.3.0.
/// * "The phase order after it is P3.3a, P3.4, P3.5, P3.6" — P3.3a shipped at `v1.4.0`, P3.4 at
///   `v1.5.0`, P3.5 across `v1.6.0`/`v1.6.1`; the shell is the 1.6.2 development version.
/// * "**964** plain / **107** ignored, and **1071** with `--include-ignored`" — the pins are
///   1240/127 and 1367.
/// * "196 vitest tests in 15 files" — 442 tests in 48 files.
/// * "page **insert** is missing" — `editor::pages::insert_pages` exists and `commands::insert_pages`
///   is registered.
/// * "two timestamped reproductions" with the third "not added to that record" — `AGENTS.md`
///   carries **three**, and the reason given here for excluding it ("the packaging workflow, not
///   the Rust test suite") is false: `release-windows.yml`'s `build-windows` job, named "Build
///   Windows installer", runs `cargo test`.
///
/// Same L-1…L-14 class: an instruction carrier stating a fact the source denies. The counts are
/// **equalities with the pins**, not substrings, so an estimate or a stale number is red; the
/// phase claims are read against the tree first, so a real reappearance is reported as a defect
/// rather than a grep mismatch.
///
/// Mutation (in `docs/P3-GAP-ANALYSIS.md`, the file this reads): restoring the count `964` must
/// fail the count assertion; restoring "no code is written for" must fail the phase assertion;
/// changing the reproduction sentence to "two" must fail the cross-document assertion.
#[test]
fn the_gap_analysis_programme_state_matches_the_tree() {
    let doc = read("docs/P3-GAP-ANALYSIS.md");
    let state = gap_analysis_programme_state(&doc).expect(
        "docs/P3-GAP-ANALYSIS.md no longer carries a `## 1. Where the programme stands` section \
         ending at `## 2.`. It is the paragraph an iteration reads to orient itself; deleting it \
         to quiet this guard would leave the programme's position unstated, not corrected.",
    );

    // Tree first. If any of these disappears, the phase genuinely regressed and this guard's
    // absence assertions would be checking a claim that is true again.
    let root = repo_root();
    assert!(
        root.join("src-tauri/src/editor/forms.rs").exists(),
        "precondition: P3.3 forms shipped as `editor/forms.rs`; if it was removed, re-read §1 \
         before editing either -- the phase assertion below is about this file."
    );
    let lib = read("src-tauri/src/lib.rs");
    for command in [
        "commands::fill_form_field",
        "commands::insert_pages",
        "commands::compress_document",
    ] {
        assert!(
            lib.contains(command),
            "precondition: `{command}` is registered in `lib.rs`. §1 says the corresponding \
             phase is not written; if that stopped being true, the tree changed, not the doc."
        );
    }
    assert!(
        root.join("src-tauri/src/ocr/mod.rs").exists(),
        "precondition: P3.5 OCR shipped as `ocr/mod.rs`"
    );

    // The counts, as equalities with the pins this file owns.
    for expected in [
        format!("**{PLAIN_PASSED}** plain"),
        format!("**{PLAIN_IGNORED}** ignored"),
        format!("**{INCLUDED_PASSED}** with"),
    ] {
        assert!(
            state.contains(&expected),
            "docs/P3-GAP-ANALYSIS.md §1 must state the pinned suite count `{expected}`. It is the \
             paragraph a reader trusts for 'is a green run normal', and a stale number there tells \
             a correct run it is a count change and should halt."
        );
    }
    let files = frontend_test_file_count();
    assert!(
        state.contains(&format!("**{files}** vitest test files")),
        "docs/P3-GAP-ANALYSIS.md §1 must state the measured frontend suite size `**{files}** \
         vitest test files` -- `vite.config.ts` collects `src/**/*.test.{{ts,tsx}}`, and that \
         glob reaches {files} files today."
    );

    // The phase-position claims that the tree denies.
    for stale in [
        "no code is written for it",
        "P3.3 forms** is the next phase",
    ] {
        assert!(
            !state.contains(stale),
            "docs/P3-GAP-ANALYSIS.md §1 still says `{stale}`, but P3.3 forms shipped in 1.3.0. \
             Describe the current position; do not reproduce the superseded sentence."
        );
    }
    assert!(
        !state.contains("page **insert** is missing"),
        "docs/P3-GAP-ANALYSIS.md §1 still says `page **insert** is missing`, but \
         `editor::pages::insert_pages` exists and `commands::insert_pages` is registered."
    );

    // The reproduction count must agree with `AGENTS.md`'s table. Two instruction carriers stating
    // different counts of the same defect is the drift this guard exists for; the table is counted
    // rather than its prose read, so a prose-only edit cannot make them appear to agree.
    let agents = read("AGENTS.md");
    let rows = k20_reproduction_rows(&agents).expect(
        "AGENTS.md no longer carries the K20 reproduction table; the K20 section's shape changed \
         and this cross-document check is now blind",
    );
    let stated = stated_reproductions(&state).expect(
        "docs/P3-GAP-ANALYSIS.md §1 no longer states an `N timestamped reproductions` count; the \
         K20 paragraph was reworded and this check cannot read it",
    );
    assert_eq!(
        stated, rows,
        "docs/P3-GAP-ANALYSIS.md §1 states {stated} timestamped reproductions while AGENTS.md's \
         K20 table carries {rows}. Both are instruction carriers; they must count the same defect \
         the same way."
    );
    assert!(
        !state.contains("not the Rust test suite"),
        "docs/P3-GAP-ANALYSIS.md §1 gives `not the Rust test suite` as the reason the third \
         reproduction is separate, but `release-windows.yml`'s `build-windows` job -- named \
         'Build Windows installer' -- runs `cargo test`. The third reproduction is the same \
         signature, not a separate intermittent."
    );
}

/// The three parsers above, fed hand-written samples so a broken one fails on its own test rather
/// than returning a plausible answer.
///
/// Each sample carries the *defect* shape beside the correct one. Without the pairs, a parser that
/// ignored its input would still satisfy the guard above by reading the real files.
#[test]
fn the_gap_analysis_parsers_read_the_shapes_they_are_given() {
    // The §1 slicer: it must stop at `## 2.`, so a count in a later section cannot satisfy §1.
    let sample = "## 1. Where the programme stands (verified)\n\n**964** plain\n\n## 2. Charter\n\n**1235** plain\n";
    assert_eq!(
        gap_analysis_programme_state(sample).as_deref(),
        Some("## 1. Where the programme stands (verified) **964** plain"),
        "the slicer must return §1 only, up to `## 2.`; a slicer that ran to the end of the file \
         would let a later section's count satisfy a §1 assertion"
    );
    assert_eq!(gap_analysis_programme_state("no heading here"), None);

    // The reproduction-row counter: a header rule and a prose line are not rows.
    let agents_sample = "## Known open defect: the Windows suite crashes intermittently\n\n\
        | Run | Commit | What it shows |\n\
        |---|---|---|\n\
        | `40908435884` attempt 1 | `3942c8c` | crashed |\n\
        | `41278018858` | `94d2d34` | crashed |\n\
        three timestamped reproductions\n\n\
        ## Recorded intermittent: something\n";
    assert_eq!(
        k20_reproduction_rows(agents_sample),
        Some(2),
        "the counter must count table rows with a backticked run id, not the header rule or the \
         prose line"
    );
    assert_eq!(
        k20_reproduction_rows("## Known open defect: the Windows suite crashes intermittently\n\nno table\n\n## Recorded intermittent: x\n"),
        None,
        "a removed table must be `None`, not `0`, so the caller fails rather than reading \
         agreement from an absence"
    );

    // The stated-count parser: a numeral and an English word both read; a reworded claim is `None`.
    assert_eq!(
        stated_reproductions("has **three** timestamped reproductions, the three rows"),
        Some(3)
    );
    assert_eq!(
        stated_reproductions("has 2 timestamped reproductions"),
        Some(2)
    );
    assert_eq!(
        stated_reproductions("the reproductions are listed below"),
        None,
        "a reworded sentence must be `None` so a moved count fails as unread, not as agreement"
    );
}

/// Everything in `docs/P3-PLAN.md` before `## 1. Phase rows`, whitespace-collapsed.
///
/// The preamble is where the programme says *where it stands*: which phases are still design-only,
/// which have shipped, and what is next. It is the first thing a reader (or a loop iteration with
/// no memory) meets in the phase plan. Returns `None` when the phase table is gone, so a deletion
/// fails as an unread preamble rather than an empty one.
///
/// Line-leading blockquote markers are stripped **before** collapsing. The preamble's claims sit
/// inside `>` blocks, and a bare [`collapse_ws`] leaves them interleaved (`for > either phase`), so
/// a sentence quoted from the source would never match — a guard that tested the shape of its own
/// reading rather than the property. Only a line-leading marker is removed, so a `>` in prose
/// survives.
fn p3_plan_preamble(text: &str) -> Option<String> {
    let end = text.find("\n## 1. Phase rows")?;
    let unquoted: String = text[..end]
        .lines()
        .map(|line| line.trim_start().strip_prefix('>').unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n");
    Some(collapse_ws(&unquoted))
}

/// The phase id of a `docs/P3-PLAN.md` row, read from inside its first `**…**` run.
///
/// `| **P3.1 — Annotations breadth** ✅ |` yields `P3.1`; `| **Rename housekeeping** ✅ |` yields
/// `Rename`, which the caller filters out. Read from the bold run rather than by scanning for
/// `P3.` so a row whose *prose* mentions another phase cannot be mistaken for that phase's row.
fn p3_plan_row_id(line: &str) -> Option<String> {
    let open = line.find("**")? + 2;
    let close = line[open..].find("**")? + open;
    line[open..close]
        .split_whitespace()
        .next()
        .map(str::to_string)
}

/// The phase rows of `docs/P3-PLAN.md` §1, each id paired with its whitespace-collapsed row text.
fn p3_plan_rows(text: &str) -> Vec<(String, String)> {
    let Some(start) = text.find("## 1. Phase rows") else {
        return Vec::new();
    };
    let rest = &text[start..];
    let end = rest.find("\n### ").unwrap_or(rest.len());
    rest[..end]
        .lines()
        .filter_map(|line| {
            let id = p3_plan_row_id(line)?;
            id.starts_with("P3.").then(|| (id, collapse_ws(line)))
        })
        .collect()
}

/// The `(first, last)` phase ids in `AGENTS.md`'s `post-1.0.0 programme (P3.x…P3.y)` phrase.
fn agents_phase_range(text: &str) -> Option<(String, String)> {
    let anchor = "the post-1.0.0 programme (";
    let at = text.find(anchor)? + anchor.len();
    let body = &text[at..];
    let end = body.find(')')?;
    let (first, last) = body[..end].split_once('…')?;
    Some((first.trim().to_string(), last.trim().to_string()))
}

/// The numeric minor of a phase id (`P3.7` → 7, `P3.6a` → 6), so ids sort by phase order rather
/// than lexically (`P3.10` must not sort below `P3.9`).
fn phase_minor(id: &str) -> Option<u32> {
    let minor = id.strip_prefix("P3.")?;
    let digits: String = minor.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// `docs/P3-PLAN.md` is the programme document, and its preamble must describe the programme that
/// exists.
///
/// ## The defect this closes
///
/// As written on 2026-12-15 the preamble said *"Design docs written 2026-11-03, awaiting
/// sign-off … Both are **design only — no code has been written for either phase**"* about the
/// rename housekeeping and P3.1 annotations. Both shipped and are hand-tested and **tagged**:
/// `v1.0.1` (product name `DocuPro`, `docs/RELEASE-NOTES.md` §1.0.1) and `v1.1.0`
/// (`editor/annotate.rs`, `editor/xfdf.rs`, `CommentPane.tsx`, §1.1.0). It also said the rename
/// *"remains the first phase"*. This is the L-1…L-15 class in the plan those rows cite for scope:
/// a reader told a shipped phase is unwritten will look for work that is done.
///
/// Two ruled phases were missing from §1 entirely. **P3.7** (2026-12-14) and **P3.8** (the same
/// ruling) are specified in `scripts/ralph/IMPLEMENTATION_PLAN.md`, and `AGENTS.md` points at this
/// file as "the post-1.0.0 programme" while its range stopped at P3.6.
///
/// And the shipped P3.4 row still claimed it *"retires `pages::merge` dead code"*. It did not:
/// `pub fn merge` is in `editor/pages.rs` with no production caller, which is why
/// `docs/P3-GAP-ANALYSIS.md` §1 records the retirement as outstanding.
///
/// ## Why the tree is read first
///
/// Each negative assertion below is only true because a phase shipped. Asserting the tree first
/// reports a genuine regression as a regression, rather than as a doc that drifted into agreement
/// with a broken build.
///
/// Mutation (each in the file the guard reads, each restored green after): re-inserting "no code
/// has been written for either phase"; deleting the P3.8 row; restoring "retires `pages::merge`
/// dead code" to the P3.4 row; and narrowing `AGENTS.md`'s range to `P3.1…P3.6`.
#[test]
fn the_phase_plan_states_the_programme_that_shipped_and_the_phases_that_were_ruled() {
    let root = repo_root();

    // Tree first. If any of these is gone the preamble's "shipped" claims would be true again,
    // and the negative assertions below would be checking a claim nothing contradicts.
    assert!(
        root.join("src-tauri/src/editor/annotate.rs").exists()
            && root.join("src-tauri/src/editor/xfdf.rs").exists(),
        "precondition: P3.1 annotations shipped as `editor/annotate.rs` and `editor/xfdf.rs`; if \
         they are gone, re-read the preamble before editing either"
    );
    let product: Value = serde_json::from_str(&read("src-tauri/tauri.conf.json"))
        .expect("tauri.conf.json is not valid JSON");
    assert_eq!(
        product.get("productName").and_then(Value::as_str),
        Some("DocuPro"),
        "precondition: the R5 rename shipped, so the product is named DocuPro"
    );
    let notes = read("docs/RELEASE-NOTES.md");
    for version in ["## 1.0.1", "## 1.1.0"] {
        assert!(
            notes.contains(version),
            "precondition: `docs/RELEASE-NOTES.md` has a `{version}` section, so the phase that \
             version belongs to shipped"
        );
    }

    let plan = read("docs/P3-PLAN.md");
    let preamble = p3_plan_preamble(&plan).expect(
        "docs/P3-PLAN.md no longer carries a `## 1. Phase rows` section. It is the programme's \
         statement of where it stands; deleting the heading to quiet this guard would leave the \
         position unstated, not corrected.",
    );

    for stale in [
        "no code has been written for either phase",
        "remains the first phase",
    ] {
        assert!(
            !preamble.contains(stale),
            "docs/P3-PLAN.md's preamble still says `{stale}`, but the rename housekeeping shipped \
             at `v1.0.1` and P3.1 at `v1.1.0`, both tagged and hand-tested. Describe the programme \
             that exists; do not reproduce the superseded sentence."
        );
    }

    // The two phases ruled on 2026-12-14 must be in §1, and the preamble must say so. Deleting the
    // rows would satisfy "no stale sentence" while leaving them unlisted, which is the same defect
    // one layer down.
    let rows = p3_plan_rows(&plan);
    assert!(
        !rows.is_empty(),
        "docs/P3-PLAN.md §1 carries no phase rows with an id; the table's shape changed and this \
         guard is now blind"
    );
    for id in ["P3.7", "P3.8"] {
        assert!(
            rows.iter().any(|(row_id, _)| row_id == id),
            "docs/P3-PLAN.md §1 has no `{id}` row, but the phase was ruled on 2026-12-14 and is \
             specified in `scripts/ralph/IMPLEMENTATION_PLAN.md`. The phase plan is where the \
             programme's order lives."
        );
        assert!(
            preamble.contains(id),
            "docs/P3-PLAN.md's preamble does not name `{id}`; a reader of the preamble alone is \
             told the programme ends at the shell"
        );
    }

    // The P3.4 row's retirement claim. `pub fn merge` is still in the tree, so a row that says the
    // phase retired it describes a change that did not happen.
    let pages = read("src-tauri/src/editor/pages.rs");
    let merge_survives = pages.contains("pub fn merge(");
    let row = rows
        .iter()
        .find(|(id, _)| id == "P3.4")
        .map(|(_, text)| text.clone())
        .expect("docs/P3-PLAN.md §1 must still carry the P3.4 row");
    if merge_survives {
        assert!(
            !row.contains("retires `pages::merge`"),
            "docs/P3-PLAN.md's P3.4 row says the phase retired `pages::merge`, but `pub fn merge` \
             is still in `editor/pages.rs` with no production caller. `docs/P3-GAP-ANALYSIS.md` §1 \
             records the retirement as outstanding; the two must not disagree."
        );
    }
    assert!(
        row.contains("insert_pages"),
        "docs/P3-PLAN.md's P3.4 row must still name `insert_pages`, the half of B1b that did \
         close. Deleting the field would satisfy the assertion above without describing the phase."
    );

    // `AGENTS.md` names this file as the post-1.0.0 programme and states its range. The range must
    // end at the last phase §1 carries, or the rule file tells every iteration the programme is
    // shorter than it is.
    let agents = read("AGENTS.md");
    let (first, last) = agents_phase_range(&agents).expect(
        "AGENTS.md no longer states a `post-1.0.0 programme (P3.x…P3.y)` range; the rule file's \
         pointer to this plan changed shape and this check is now blind",
    );
    assert_eq!(
        first, "P3.1",
        "AGENTS.md's phase range starts at `{first}`; the programme is P3.1 onward"
    );
    let highest = rows
        .iter()
        .filter_map(|(id, _)| phase_minor(id).map(|minor| (minor, id.clone())))
        .max()
        .expect("the phase rows carry at least one parseable id");
    assert_eq!(
        last, highest.1,
        "AGENTS.md says the post-1.0.0 programme ends at `{last}`, but `docs/P3-PLAN.md` §1's last \
         phase is `{}`. The rule file points at the plan for the order, so the two must end \
         together.",
        highest.1
    );
}

/// The four parsers above, fed hand-written samples. Each carries the *defect* shape beside the
/// correct one, so a parser that ignored its input would fail here rather than pass the guard.
#[test]
fn the_phase_plan_parsers_read_the_shapes_they_are_given() {
    let sample = "# P3 — PLAN\n\nStatus: approved.\n\n> **Delivered:** the rename housekeeping.\n> It shipped at `v1.0.1`.\n\n## 1. Phase rows\n\n| Phase | Delivers |\n|---|---|\n| **Rename housekeeping** ✅ | name |\n| **P3.1 — Annotations breadth** ✅ | palette |\n| **P3.6a — UX architecture** | design |\n| **P3.8 — the selectable-text layer** | text layer |\n\n### P3.1 — CLOSED at v1.1.0\n\nbody mentions P3.4 and P3.8 here\n";

    // The blockquote markers must be gone *before* the collapse, or a sentence quoted from the
    // source reads `for > either phase` and can never match. That exact shape made this guard's
    // first stale-string assertion vacuous when it was written.
    assert_eq!(
        p3_plan_preamble(sample).as_deref(),
        Some(
            "# P3 — PLAN Status: approved. **Delivered:** the rename housekeeping. It shipped at \
             `v1.0.1`."
        ),
        "the preamble slicer must strip line-leading `>` markers and stop at `## 1. Phase rows`, \
         so a quoted claim matches the source sentence and nothing in the table or a later \
         section can satisfy it"
    );
    assert_eq!(
        p3_plan_preamble("no table heading here"),
        None,
        "a removed phase table must be `None`, not an empty preamble"
    );

    assert_eq!(
        p3_plan_row_id("| **P3.1 — Annotations breadth** ✅ | palette |"),
        Some("P3.1".into())
    );
    assert_eq!(
        p3_plan_row_id("| **Rename housekeeping** ✅ | name |"),
        Some("Rename".into())
    );
    assert_eq!(
        p3_plan_row_id("|---|---|"),
        None,
        "a header rule is not a row"
    );

    let ids: Vec<String> = p3_plan_rows(sample).into_iter().map(|(id, _)| id).collect();
    assert_eq!(
        ids,
        vec!["P3.1".to_string(), "P3.6a".to_string(), "P3.8".to_string()],
        "only rows whose bold run starts with `P3.` count, and the slicer must stop at `### `, so a \
         phase named in the closure prose is not read as a row"
    );
    assert!(
        p3_plan_rows("## 1. Phase rows\n\nno rows\n").is_empty(),
        "a table with no phase rows yields none, so the caller's `is_empty` check can fail loudly"
    );

    assert_eq!(
        agents_phase_range("- `docs/P3-PLAN.md` — the post-1.0.0 programme (P3.1…P3.8). Phases"),
        Some(("P3.1".to_string(), "P3.8".to_string()))
    );
    assert_eq!(
        agents_phase_range("the post-1.0.0 programme is described elsewhere"),
        None,
        "a reworded range must be `None`, so it fails as unread rather than as agreement"
    );

    assert_eq!(phase_minor("P3.7"), Some(7));
    assert_eq!(
        phase_minor("P3.6a"),
        Some(6),
        "a letter suffix sorts with its number"
    );
    assert!(
        phase_minor("P3.10") > phase_minor("P3.9"),
        "ids sort by phase order, not lexically"
    );
    assert_eq!(phase_minor("Rename"), None);
}
