//! P3.13.1/P3.13.2: in-refusal alternatives on a `fits-width` refusal and multi-line growth.
//!
//! The width gate's refusal stays (P3.13 D2). These tests pin what the refusal now *offers*:
//! the shrink and reduced-font-size alternatives with their computed values, the extend
//! alternative only when a following line exists, the readable floor that omits an unreadable
//! route, the text-state operators a chosen fit writes and restores, and the honest refusal
//! when even a chosen fit still does not fit.

use std::path::{Path, PathBuf};

use document_reader_lib::editor::afm;
use document_reader_lib::editor::textedit::{self, EditOutcome, TextFit};
use document_reader_lib::editor::textlocate::{self, RawRun};
use document_reader_lib::model::{AppError, TextOverflowAlternatives};
use lopdf::content::Content;
use lopdf::Object;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn load(path: &Path) -> lopdf::Document {
    lopdf::Document::load(path).unwrap_or_else(|e| panic!("could not load {}: {e}", path.display()))
}

fn first_run(document: &lopdf::Document) -> RawRun {
    let page_id = textlocate::page_id(document, 0).unwrap();
    textlocate::locate_runs(document, page_id).unwrap()[0].clone()
}

fn edit(
    document: &mut lopdf::Document,
    run: &RawRun,
    replacement: &str,
    old_width: f32,
    new_width: f32,
    fit: Option<TextFit>,
) -> Result<EditOutcome, AppError> {
    let measure = move |_text: &str| Ok(new_width);
    let request = textedit::EditRequest {
        page: 0,
        run_id: run.id.clone(),
        expected: run.text.clone(),
        replacement: replacement.to_string(),
        old_width,
        font_size: run.font_size,
        allow_substitution: true,
        fragments: Vec::new(),
        range: Vec::new(),
        measure: &measure,
    };
    textedit::edit_with_fit(document, &request, fit)
}

fn edit_measured(
    document: &mut lopdf::Document,
    run: &RawRun,
    replacement: &str,
    old_width: f32,
    fit: Option<TextFit>,
) -> Result<EditOutcome, AppError> {
    let size = run.font_size;
    let measure = move |text: &str| {
        afm::text_width("Helvetica", text, size)
            .ok_or_else(|| AppError::TextRunNotEditable("cannot measure the text".into()))
    };
    let request = textedit::EditRequest {
        page: 0,
        run_id: run.id.clone(),
        expected: run.text.clone(),
        replacement: replacement.to_string(),
        old_width,
        font_size: run.font_size,
        allow_substitution: true,
        fragments: Vec::new(),
        range: Vec::new(),
        measure: &measure,
    };
    textedit::edit_with_fit(document, &request, fit)
}

fn page_content_bytes(document: &lopdf::Document) -> Vec<u8> {
    let page_id = textlocate::page_id(document, 0).unwrap();
    document.get_page_content(page_id)
}

fn page_operations(document: &lopdf::Document) -> Vec<lopdf::content::Operation> {
    Content::decode(&page_content_bytes(document))
        .expect("page content decodes")
        .operations
}

fn fits_refusal(error: AppError) -> (String, document_reader_lib::model::TextOverflowAlternatives) {
    match error {
        AppError::TextRunFitsWidth {
            message,
            alternatives,
        } => (message, alternatives),
        other => panic!("expected a TextRunFitsWidth refusal, got {other:?}"),
    }
}

#[test]
fn a_width_refusal_offers_shrink_font_size_and_extend_when_a_line_follows() {
    let mut document = load(&fixture("simple-winansi.pdf"));
    let run = first_run(&document);
    assert_eq!(run.text, "ALPHA");

    let error = edit(&mut document, &run, "ALPHABETIC", 38.7, 41.3, None)
        .expect_err("the replacement is wider than the run's quota");
    let (message, alternatives) = fits_refusal(error);

    // Both measured widths remain verbatim, and the gate is still named.
    assert!(message.contains("41.3"), "{message}");
    assert!(message.contains("38.7"), "{message}");
    assert!(message.contains("fits-width"), "{message}");

    let shrink = alternatives.shrink_percent.expect("shrink is readable");
    assert!((shrink - 93.704).abs() < 0.05, "shrink was {shrink}");
    let font_size = alternatives.font_size.expect("reduced font is readable");
    assert!(
        (font_size - 22.488).abs() < 0.05,
        "font size was {font_size}"
    );
    assert!(
        alternatives.following_line,
        "simple-winansi has a second line"
    );

    // The message names all three ways forward when all three exist.
    assert!(
        message.contains("shrink the replacement to 94%"),
        "{message}"
    );
    assert!(
        message.contains("reduce the font size to 22.5pt"),
        "{message}"
    );
    assert!(
        message.contains("extend onto the following line"),
        "{message}"
    );
}

#[test]
fn a_width_refusal_omits_extend_when_no_line_follows() {
    let mut document = load(&fixture("too-wide.pdf"));
    let run = first_run(&document);
    assert_eq!(run.text, "HI");

    let error = edit(&mut document, &run, "ALPHABETIC", 38.7, 41.3, None)
        .expect_err("the replacement is wider than the run's quota");
    let (message, alternatives) = fits_refusal(error);

    assert!(!alternatives.following_line, "too-wide.pdf is one line");
    assert!(
        !message.contains("extend onto the following line"),
        "a line that does not follow must not be offered: {message}"
    );
    assert!(alternatives.shrink_percent.is_some());
    assert!(alternatives.font_size.is_some());
}

#[test]
fn a_width_refusal_omits_alternatives_below_the_readable_floor() {
    let mut document = load(&fixture("too-wide.pdf"));
    let run = first_run(&document);

    // A tenfold overflow would need 10% horizontal scale or a 2.4pt face: both below the
    // readable floor, so neither is offered.
    let error = edit(&mut document, &run, "ALPHABETIC", 10.0, 100.0, None)
        .expect_err("the replacement is far wider than the run's quota");
    let (message, alternatives) = fits_refusal(error);

    assert!(alternatives.shrink_percent.is_none());
    assert!(alternatives.font_size.is_none());
    assert!(!alternatives.following_line);
    assert!(
        !message.contains("you can "),
        "no unreadable route may be named: {message}"
    );
    assert!(message.contains("100.0"), "{message}");
    assert!(message.contains("10.0"), "{message}");
}

#[test]
fn choosing_shrink_writes_tz_around_the_run_and_undo_restores_the_stream() {
    let mut document = load(&fixture("simple-winansi.pdf"));
    let before = page_content_bytes(&document);
    let run = first_run(&document);

    let outcome = edit(
        &mut document,
        &run,
        "ALPHABETIC",
        38.7,
        41.3,
        Some(TextFit::Shrink),
    )
    .expect("shrink is a readable alternative");

    let operations = page_operations(&document);
    let shown = operations
        .iter()
        .position(|op| {
            op.operator == "Tj"
                && op.operands.iter().any(|operand| {
                    operand
                        .as_str()
                        .map(|bytes| bytes == b"ALPHABETIC")
                        .unwrap_or(false)
                })
        })
        .expect("the replacement Tj is in the stream");

    let scale = &operations[shown - 1];
    assert_eq!(scale.operator, "Tz", "the showing op is preceded by Tz");
    let percent = scale.operands[0].as_float().unwrap();
    assert!((percent - 93.704).abs() < 0.05, "Tz was {percent}");

    let restore = &operations[shown + 1];
    assert_eq!(
        restore.operator, "Tz",
        "the showing op is followed by a restore"
    );
    let restored = restore.operands[0].as_float().unwrap();
    assert!(
        (restored - 100.0).abs() < 0.01,
        "restored Tz was {restored}"
    );

    // The run reads back as the replacement, and one undo restores the exact stream.
    let page_id = textlocate::page_id(&document, 0).unwrap();
    let after = textlocate::locate_runs(&document, page_id).unwrap();
    assert_eq!(after[0].text, "ALPHABETIC");

    textedit::revert(&mut document, &outcome.inverse).expect("the inverse replays");
    assert_eq!(
        page_content_bytes(&document),
        before,
        "one undo restores the exact pre-edit stream"
    );
}

#[test]
fn choosing_font_size_writes_a_smaller_tf_and_restores_the_original() {
    let mut document = load(&fixture("simple-winansi.pdf"));
    let before = page_content_bytes(&document);
    let run = first_run(&document);

    let outcome = edit(
        &mut document,
        &run,
        "ALPHABETIC",
        38.7,
        41.3,
        Some(TextFit::FontSize),
    )
    .expect("a reduced font size is a readable alternative");

    let operations = page_operations(&document);
    let shown = operations
        .iter()
        .position(|op| {
            op.operator == "Tj"
                && op.operands.iter().any(|operand| {
                    operand
                        .as_str()
                        .map(|bytes| bytes == b"ALPHABETIC")
                        .unwrap_or(false)
                })
        })
        .expect("the replacement Tj is in the stream");

    let smaller = &operations[shown - 1];
    assert_eq!(smaller.operator, "Tf");
    let size = smaller.operands[1].as_float().unwrap();
    assert!((size - 22.488).abs() < 0.05, "Tf size was {size}");

    let restore = &operations[shown + 1];
    assert_eq!(restore.operator, "Tf");
    let restored = restore.operands[1].as_float().unwrap();
    assert!((restored - 24.0).abs() < 0.01, "restored Tf was {restored}");

    textedit::revert(&mut document, &outcome.inverse).expect("the inverse replays");
    assert_eq!(page_content_bytes(&document), before);
}

#[test]
fn a_fit_that_is_still_too_wide_refuses_and_leaves_the_document_untouched() {
    for choice in [TextFit::Shrink, TextFit::FontSize] {
        let mut document = load(&fixture("too-wide.pdf"));
        let before = page_content_bytes(&document);
        let run = first_run(&document);

        let error = edit(&mut document, &run, "ALPHABETIC", 10.0, 100.0, Some(choice))
            .expect_err("a fit below its readable floor must still refuse");
        let (message, alternatives) = fits_refusal(error);

        assert!(message.contains("fits-width"), "{message}");
        assert!(message.contains("100.0"), "{message}");
        assert!(message.contains("10.0"), "{message}");
        assert!(alternatives.shrink_percent.is_none());
        assert!(alternatives.font_size.is_none());
        assert_eq!(
            page_content_bytes(&document),
            before,
            "a refused choice must not write anything"
        );
    }
}

#[test]
fn a_choice_is_ignored_when_the_replacement_already_fits() {
    let mut document = load(&fixture("simple-winansi.pdf"));
    let run = first_run(&document);

    let outcome = edit(
        &mut document,
        &run,
        "BRAVO",
        38.7,
        39.0,
        Some(TextFit::Shrink),
    )
    .expect("the replacement already fits");

    // No fit was needed, so the ordinary byte-level edit ran: no Tz wrapper was inserted.
    assert!(outcome.inverse.ops.is_none());
    assert_eq!(outcome.inverse.old_bytes, b"ALPHA");
    assert_eq!(outcome.inverse.new_bytes, b"BRAVO");
    assert!(
        page_operations(&document)
            .iter()
            .all(|op| op.operator != "Tz"),
        "a fitting replacement must not be scaled"
    );
}

#[test]
fn a_fits_width_error_serializes_its_code_message_and_alternatives() {
    let error = AppError::TextRunFitsWidth {
        message: "needs 41.3pt, available 38.7pt".to_string(),
        alternatives: TextOverflowAlternatives {
            shrink_percent: Some(93.7),
            font_size: Some(22.5),
            following_line: true,
        },
    };
    let value = serde_json::to_value(&error).expect("the error serializes");

    assert_eq!(value["code"], "TEXT_RUN_NOT_EDITABLE");
    assert_eq!(value["message"], "needs 41.3pt, available 38.7pt");
    let shrink = value["alternatives"]["shrinkPercent"]
        .as_f64()
        .expect("shrink percent travels under its camelCase name");
    assert!((shrink - 93.7).abs() < 0.001, "shrink was {shrink}");
    let size = value["alternatives"]["fontSize"]
        .as_f64()
        .expect("font size travels under its camelCase name");
    assert!((size - 22.5).abs() < 0.001, "font size was {size}");
    assert_eq!(value["alternatives"]["followingLine"], true);

    // Every other error keeps the ordinary two-field shape the app reads.
    let plain = serde_json::to_value(AppError::TextRunNotEditable("refused".into())).unwrap();
    assert_eq!(plain["code"], "TEXT_RUN_NOT_EDITABLE");
    assert!(plain.get("alternatives").is_none());
}

#[test]
fn extending_onto_the_following_line_flows_the_remainder_into_it() {
    let mut document = load(&fixture("reflow-line-near-edge.pdf"));
    let before = page_content_bytes(&document);
    let run = first_run(&document);
    assert_eq!(run.text, "ALPHA ");
    assert_eq!(run.advance, 85.368_f32);

    let outcome = edit_measured(
        &mut document,
        &run,
        "ALPHAi extended ",
        run.advance,
        Some(TextFit::Extend),
    )
    .expect("a replacement that overflows line 1 extends onto the following line");
    assert!(
        outcome.inverse.ops.is_some(),
        "a write across two operations must record one vector inverse"
    );

    let page_id = textlocate::page_id(&document, 0).unwrap();
    let after = textlocate::locate_runs(&document, page_id).unwrap();
    let texts: Vec<&str> = after.iter().map(|r| r.text.as_str()).collect();
    assert!(texts.contains(&"ALPHAi"), "{texts:?}");
    assert!(
        !texts.contains(&"ALPHAi extended "),
        "the whole replacement must not stay on line 1: {texts:?}"
    );
    assert!(
        !after
            .iter()
            .any(|r| (r.baseline() - 700.0).abs() < 0.5 && r.text == "BETA"),
        "the old tail must leave line 1 with the overflow: {texts:?}"
    );
    let line2 = after
        .iter()
        .find(|r| (r.baseline() - 640.0).abs() < 0.5)
        .expect("line 2 survived");
    assert_eq!(line2.text, "extended BETA WXYZ");
    assert!((line2.page_origin.0 - 72.0).abs() < 0.05);

    textedit::revert(&mut document, &outcome.inverse).expect("the inverse replays");
    assert_eq!(page_content_bytes(&document), before);
}

#[test]
fn extending_a_single_run_line_flows_the_remainder_into_the_following_line() {
    let mut document = load(&fixture("simple-winansi.pdf"));
    let page_id = textlocate::page_id(&document, 0).unwrap();
    let mut content = Content::decode(&document.get_page_content(page_id)).unwrap();
    for operation in &mut content.operations {
        if operation.operator == "Td"
            && operation.operands.len() == 2
            && operation.operands[1].as_float().ok() == Some(700.0)
        {
            // Put line 1 near the right edge so the replacement overflows it.
            operation.operands[0] = Object::Integer(500);
        }
        if operation.operator == "Tf" {
            operation.operands[1] = Object::Integer(24);
        }
        if operation.operator == "Tj"
            && operation
                .operands
                .first()
                .and_then(|operand| operand.as_str().ok())
                .map(|bytes| bytes.starts_with(b"Document"))
                .unwrap_or(false)
        {
            operation.operands[0] = Object::string_literal("WXYZ");
        }
    }
    document
        .change_page_content(page_id, content.encode().unwrap())
        .unwrap();
    let before = page_content_bytes(&document);

    let runs = textlocate::locate_runs(&document, page_id).unwrap();
    let run = runs.iter().find(|r| r.text == "ALPHA").expect("ALPHA");
    let outcome = edit_measured(
        &mut document,
        run,
        "ALPHAi extended",
        run.advance,
        Some(TextFit::Extend),
    )
    .expect("a single-run line extends onto the following line");

    let after = textlocate::locate_runs(&document, page_id).unwrap();
    let texts: Vec<&str> = after.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(texts, vec!["ALPHAi", "extended WXYZ"]);

    textedit::revert(&mut document, &outcome.inverse).expect("the inverse replays");
    assert_eq!(page_content_bytes(&document), before);
}

#[test]
fn extending_refuses_honestly_when_the_following_line_has_no_room() {
    let mut document = load(&fixture("reflow-line-near-edge.pdf"));
    let before = page_content_bytes(&document);
    let run = first_run(&document);
    let replacement = format!("ALPHAi {}", "word ".repeat(20));

    let error = edit_measured(
        &mut document,
        &run,
        &replacement,
        run.advance,
        Some(TextFit::Extend),
    )
    .expect_err("the following line has no room for the whole remainder");
    let message = error.to_string();
    assert!(message.contains("fits-width"), "{message}");
    assert!(message.contains("following line"), "{message}");
    assert_eq!(
        page_content_bytes(&document),
        before,
        "a refused extension must write nothing"
    );
}

#[test]
fn extending_refuses_when_the_replacement_has_no_word_break() {
    let mut document = load(&fixture("reflow-line-near-edge.pdf"));
    let before = page_content_bytes(&document);
    let run = first_run(&document);

    let error = edit_measured(
        &mut document,
        &run,
        "ALPHAiEXTENDED",
        run.advance,
        Some(TextFit::Extend),
    )
    .expect_err("a single unbroken word cannot be split across lines");
    let message = error.to_string();
    assert!(message.contains("fits-width"), "{message}");
    assert!(message.contains("word break"), "{message}");
    assert_eq!(page_content_bytes(&document), before);
}

#[test]
fn extending_refuses_when_no_following_line_exists() {
    let mut document = load(&fixture("too-wide.pdf"));
    let before = page_content_bytes(&document);
    let run = first_run(&document);

    let error = edit_measured(
        &mut document,
        &run,
        "ALPHAi extended",
        run.advance,
        Some(TextFit::Extend),
    )
    .expect_err("there is no following line to extend onto");
    let message = error.to_string();
    assert!(message.contains("fits-width"), "{message}");
    assert!(message.contains("following line"), "{message}");
    assert_eq!(page_content_bytes(&document), before);
}
