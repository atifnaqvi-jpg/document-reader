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
use lopdf::content::{Content, Operation};
use lopdf::Object;
use lopdf::{dictionary, Dictionary, Document, Stream};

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

// --- P3.13.4: the fits-width alternatives on a merged run ---------------------------

fn winansi_helvetica() -> Dictionary {
    dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    }
}

fn document_with_operations(operations: Vec<Operation>) -> Document {
    let mut document = Document::with_version("1.4");
    let pages_id = document.new_object_id();
    let font_id = document.add_object(winansi_helvetica());
    let resources_id = document.add_object(dictionary! {
        "Font" => dictionary! { "F1" => font_id },
    });
    let content = Content { operations };
    let content_id = document.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
    let page_id = document.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Contents" => content_id,
        "Resources" => resources_id,
    });
    document.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => Object::Array(vec![Object::Reference(page_id)]),
            "Count" => 1,
        }),
    );
    let catalog_id = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    document.trailer.set("Root", catalog_id);
    document.renumber_objects();
    document
}

/// A line 1 merged run spread over two showing operations (`AL` and `PHA `), with a single
/// same-font run `WXYZ` on the following line.
fn merged_two_op_document(near_edge: bool) -> Document {
    let x: i64 = if near_edge { 452 } else { 72 };
    document_with_operations(vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec!["F1".into(), 24.into()]),
        Operation::new("Td", vec![x.into(), 700.into()]),
        Operation::new("Tj", vec![Object::string_literal("AL")]),
        Operation::new("Tj", vec![Object::string_literal("PHA ")]),
        // The following line is placed by its own Tm, as a single run of the same font/size.
        Operation::new(
            "Tm",
            vec![
                1.into(),
                0.into(),
                0.into(),
                1.into(),
                72.into(),
                640.into(),
            ],
        ),
        Operation::new("Tj", vec![Object::string_literal("WXYZ")]),
        Operation::new("ET", vec![]),
    ])
}

fn merged_runs(document: &Document) -> (RawRun, RawRun) {
    let page_id = textlocate::page_id(document, 0).unwrap();
    let runs = textlocate::locate_runs(document, page_id).unwrap();
    assert_eq!(
        runs.len(),
        3,
        "two fragments on line 1 and one run below: {runs:?}"
    );
    assert_eq!(runs[0].text, "AL");
    assert_eq!(runs[1].text, "PHA ");
    (runs[0].clone(), runs[1].clone())
}

fn merged_request<'a>(
    head: &RawRun,
    tail: &RawRun,
    replacement: &'a str,
    old_width: f32,
    measure: &'a dyn Fn(&str) -> Result<f32, AppError>,
) -> textedit::EditRequest<'a> {
    textedit::EditRequest {
        page: 0,
        run_id: head.id.clone(),
        expected: head.text.clone(),
        replacement: replacement.to_string(),
        old_width,
        font_size: head.font_size,
        allow_substitution: true,
        fragments: vec![textedit::FragmentRef {
            run_id: tail.id.clone(),
            text: tail.text.clone(),
        }],
        range: Vec::new(),
        measure,
    }
}

#[test]
fn merged_run_shrink_and_font_size_apply_to_the_whole_run_and_undo_restores_the_stream() {
    for choice in [TextFit::Shrink, TextFit::FontSize] {
        let mut document = merged_two_op_document(false);
        let before = page_content_bytes(&document);
        let (head, tail) = merged_runs(&document);
        let fixed = |_text: &str| Ok(91.0_f32);
        let request = merged_request(&head, &tail, "ALPHABETIC", 85.368, &fixed);

        let outcome = textedit::edit_with_fit(&mut document, &request, Some(choice))
            .unwrap_or_else(|e| panic!("{choice:?} applies to the merged run: {e:?}"));

        // The whole replacement sits in the head showing op, the tail op is cleared, and the
        // fit wraps that head op - so the scale/size applies to the whole merged text.
        let page_id = textlocate::page_id(&document, 0).unwrap();
        let after = textlocate::locate_runs(&document, page_id).unwrap();
        assert_eq!(
            after.len(),
            2,
            "an empty tail run is skipped by the locator: {after:?}"
        );
        assert_eq!(after[0].text, "ALPHABETIC", "head carries the replacement");
        assert_eq!(after[1].text, "WXYZ", "the following line is untouched");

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
        match choice {
            TextFit::Shrink => {
                assert_eq!(operations[shown - 1].operator, "Tz");
                let percent = operations[shown - 1].operands[0].as_float().unwrap();
                assert!((percent - 93.811).abs() < 0.05, "Tz was {percent}");
                assert_eq!(operations[shown + 1].operator, "Tz");
            }
            TextFit::FontSize => {
                assert_eq!(operations[shown - 1].operator, "Tf");
                let size = operations[shown - 1].operands[1].as_float().unwrap();
                assert!((size - 22.515).abs() < 0.05, "Tf size was {size}");
                assert_eq!(operations[shown + 1].operator, "Tf");
            }
            TextFit::Extend => unreachable!(),
        }

        textedit::revert(&mut document, &outcome.inverse).expect("one undo replays");
        assert_eq!(
            page_content_bytes(&document),
            before,
            "one undo restores the exact pre-edit stream with the tail fragment intact"
        );
    }
}

#[test]
fn merged_run_extends_onto_the_following_line() {
    let mut document = merged_two_op_document(true);
    let before = page_content_bytes(&document);
    let (head, tail) = merged_runs(&document);
    let size = head.font_size;
    let measure = move |text: &str| {
        afm::text_width("Helvetica", text, size)
            .ok_or_else(|| AppError::TextRunNotEditable("cannot measure the text".into()))
    };
    let old_width = afm::text_width("Helvetica", "ALPHA ", size).expect("Helvetica covers ALPHA");
    let request = merged_request(&head, &tail, "ALPHAi extended", old_width, &measure);

    let outcome = textedit::edit_with_fit(&mut document, &request, Some(TextFit::Extend))
        .expect("a merged run extends onto the following line");

    let page_id = textlocate::page_id(&document, 0).unwrap();
    let after = textlocate::locate_runs(&document, page_id).unwrap();
    let texts: Vec<&str> = after.iter().map(|r| r.text.as_str()).collect();
    assert!(texts.contains(&"ALPHAi"), "{texts:?}");
    let line2 = after
        .iter()
        .find(|r| (r.baseline() - 640.0).abs() < 0.5)
        .expect("line 2 survived");
    assert_eq!(line2.text, "extended WXYZ", "{texts:?}");
    assert!(!texts.contains(&"ALPHAi extended"), "{texts:?}");

    textedit::revert(&mut document, &outcome.inverse).expect("one undo replays");
    assert_eq!(page_content_bytes(&document), before);
}

#[test]
fn a_merged_run_sharing_its_showing_operation_refuses_the_fit_in_its_own_words() {
    let document = document_with_operations(vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec!["F1".into(), 24.into()]),
        Operation::new("Td", vec![72.into(), 700.into()]),
        Operation::new(
            "TJ",
            vec![Object::Array(vec![
                Object::string_literal("H"),
                Object::Integer(-4),
                Object::string_literal("I"),
                Object::Integer(-2000),
                Object::string_literal("THERE"),
            ])],
        ),
        Operation::new("ET", vec![]),
    ]);
    let page_id = textlocate::page_id(&document, 0).unwrap();
    let runs = textlocate::locate_runs(&document, page_id).unwrap();
    assert_eq!(runs.len(), 3, "H, I and the unselected THERE: {runs:?}");
    assert_eq!(runs[0].text, "H");
    assert_eq!(runs[1].text, "I");
    assert_eq!(runs[2].text, "THERE");

    let fixed = |_text: &str| Ok(20.0_f32);
    let request = merged_request(&runs[0], &runs[1], "HI THERE", 10.0, &fixed);

    let mut plain = document.clone();
    let original = textedit::edit_with_fit(&mut plain, &request, None)
        .expect_err("the ordinary replacement is too wide");
    let original_message = original.to_string();

    let mut chosen = document.clone();
    let before = page_content_bytes(&chosen);
    let refused = textedit::edit_with_fit(&mut chosen, &request, Some(TextFit::Shrink))
        .expect_err("the chosen fit cannot scale the shared showing operation");
    let message = refused.to_string();

    assert!(message.contains("fits-width"), "{message}");
    assert!(
        message.contains("shares its showing operation"),
        "the refusal must say why the chosen fit cannot apply: {message}"
    );
    assert_ne!(
        message, original_message,
        "a fit that cannot apply must not repeat the original refusal verbatim"
    );
    assert_eq!(
        page_content_bytes(&chosen),
        before,
        "a refusal must write nothing"
    );
}
