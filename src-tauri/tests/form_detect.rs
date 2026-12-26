//! P3.12.4 — auto-detect form fields.
//!
//! A detect pass reads the page's text runs and proposes likely fillable areas from labelled
//! lines. Nothing is created by the detect itself: a proposal is only a suggestion, and it
//! becomes a real AcroForm field only when the caller accepts it through `create_field_to`
//! (the same writer P3.12.2 uses).

use std::path::Path;

use document_reader_lib::editor::detect::{detect_fields, FieldProposal};
use document_reader_lib::editor::forms::{
    create_field_to, fill_to, open_bytes, FillValue, NewField,
};
use lopdf::{dictionary, Document, Object, Stream};

fn labelled_pdf(width: f32, height: f32, labels: &[(&str, f32)]) -> Vec<u8> {
    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();
    let font_id = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    });
    let resources_id = document.add_object(dictionary! {
        "Font" => dictionary! { "F1" => font_id },
    });
    let mut content = String::new();
    for (text, y) in labels {
        content.push_str(&format!("BT /F1 12 Tf 72 {y} Td ({text}) Tj ET\n"));
    }
    let content_id = document.add_object(Stream::new(dictionary! {}, content.into_bytes()));
    let page_id = document.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "Contents" => content_id,
        "MediaBox" => Object::Array(vec![
            0.into(),
            0.into(),
            Object::Real(width),
            Object::Real(height),
        ]),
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
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).expect("fixture writes");
    bytes
}

fn write_source(dir: &Path, bytes: &[u8]) -> std::path::PathBuf {
    let path = dir.join("source.pdf");
    std::fs::write(&path, bytes).expect("fixture writes");
    path
}

#[test]
fn a_page_with_labelled_areas_proposes_text_and_signature_fields() {
    let bytes = labelled_pdf(
        612.0,
        792.0,
        &[
            ("Customer name:", 700.0),
            ("Date:", 660.0),
            ("Signature:", 620.0),
            (
                "This paragraph is ordinary prose and asks for nothing.",
                580.0,
            ),
        ],
    );

    let proposals = detect_fields(&bytes, 0).expect("detect pass succeeds");
    let names: Vec<&str> = proposals.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["customer_name", "date", "signature"]);

    let customer = &proposals[0];
    assert_eq!(customer.field_type, "text");
    assert_eq!(customer.page, 0);
    assert_eq!(customer.label, "Customer name:");
    assert!(
        customer.rect[0] > 72.0,
        "the proposed field must sit to the right of its label, not over it"
    );
    assert!(customer.rect[2] > customer.rect[0] + 40.0);
    assert!(
        (customer.rect[1] - 700.0).abs() < 12.0 && customer.rect[3] > 700.0,
        "the proposal should straddle the label's baseline: {:?}",
        customer.rect
    );

    let signature = &proposals[2];
    assert_eq!(signature.field_type, "signature");
    assert_eq!(signature.label, "Signature:");
}

#[test]
fn an_accepted_proposal_becomes_a_real_field() {
    let dir = tempfile::tempdir().expect("temp dir");
    let source_bytes = labelled_pdf(612.0, 792.0, &[("Customer name:", 700.0)]);
    let source = write_source(dir.path(), &source_bytes);
    let proposal: FieldProposal = detect_fields(&source_bytes, 0).expect("detect").remove(0);

    let target = dir.path().join("created.pdf");
    create_field_to(&source, &target, &proposal.to_new_field(), |path| {
        path.exists()
    })
    .expect("accepting a proposal creates the field");

    let saved = std::fs::read(&target).expect("copy readable");
    let field = open_bytes(saved.clone())
        .expect("the saved copy lists its fields")
        .field("customer_name")
        .expect("the accepted proposal is listed")
        .clone();
    assert_eq!(field.field_type, "Tx");
    assert_eq!(field.rects.len(), 1);
    for (got, want) in field.rects[0].iter().zip(proposal.rect.iter()) {
        assert!((got - want).abs() < 0.01, "rect moved: {got} vs {want}");
    }
    assert_eq!(field.rect_pages, vec![Some(0)]);

    let filled = dir.path().join("filled.pdf");
    fill_to(
        &target,
        &filled,
        &[FillValue {
            name: "customer_name".to_string(),
            value: "Ada".to_string(),
        }],
        |path| path.exists(),
    )
    .expect("the accepted field can be filled");
    let reopened = open_bytes(std::fs::read(&filled).unwrap()).unwrap();
    assert_eq!(
        reopened
            .field("customer_name")
            .and_then(|field| field.value.clone()),
        Some("Ada".to_string())
    );
}

#[test]
fn a_page_with_no_labelled_areas_proposes_nothing() {
    let bytes = labelled_pdf(
        612.0,
        792.0,
        &[
            ("Just a paragraph of prose.", 700.0),
            ("No blanks here.", 660.0),
        ],
    );
    let proposals = detect_fields(&bytes, 0).expect("detect succeeds");
    assert!(
        proposals.is_empty(),
        "a page with no fillable labels proposes nothing, got {proposals:?}"
    );
}

#[test]
fn repeated_labels_get_distinct_field_names() {
    let bytes = labelled_pdf(
        612.0,
        792.0,
        &[("Name:", 700.0), ("Name:", 660.0), ("Name:", 620.0)],
    );
    let proposals = detect_fields(&bytes, 0).expect("detect succeeds");
    let names: Vec<String> = proposals.into_iter().map(|p| p.name).collect();
    assert_eq!(names, vec!["name", "name_2", "name_3"]);
}

#[test]
fn proposals_stay_inside_the_page_box() {
    let bytes = labelled_pdf(300.0, 792.0, &[("Customer name:", 700.0)]);
    let proposals = detect_fields(&bytes, 0).expect("detect succeeds");
    assert_eq!(proposals.len(), 1);
    let rect = proposals[0].rect;
    assert!(rect[0] >= 0.0 && rect[1] >= 0.0);
    assert!(
        rect[2] <= 300.0 - 36.0 + 0.01,
        "a proposal must not run off the page: {:?}",
        rect
    );
    assert!(rect[3] <= 792.0);
}

#[test]
fn a_page_outside_the_document_is_refused() {
    let bytes = labelled_pdf(612.0, 792.0, &[("Name:", 700.0)]);
    let error = detect_fields(&bytes, 4).expect_err("page 5 must not exist");
    assert!(
        error.to_string().contains("out of range") || error.to_string().contains("page"),
        "the refusal must name the page: {error}"
    );
}

#[test]
fn detect_does_not_write_or_modify_the_source_bytes() {
    let bytes = labelled_pdf(612.0, 792.0, &[("Customer name:", 700.0)]);
    let before = bytes.clone();
    let _ = detect_fields(&bytes, 0).expect("detect succeeds");
    assert_eq!(bytes, before, "detecting is read-only");
    let document = Document::load_mem(&bytes).expect("still opens");
    assert!(
        document.catalog().unwrap().get(b"AcroForm").is_err(),
        "detecting must not add an /AcroForm to the document"
    );
}

// Keep `NewField` in scope for the acceptance helper's type, and make sure the proposal's
// shape is the same type `create_field_to` consumes.
const _: fn(&FieldProposal) -> NewField = FieldProposal::to_new_field;
