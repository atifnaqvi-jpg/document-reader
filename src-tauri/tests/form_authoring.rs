//! P3.12.2 — form field authoring.
//!
//! A Prepare Form field is written as a real AcroForm field through the edited-copy discipline:
//! the source is never touched, the saved copy lists the new field, and filling that field in a
//! reopened copy works. The types covered are the six the design names: text, checkbox, radio,
//! list, dropdown and signature.

use std::path::Path;

use document_reader_lib::editor::forms::{
    create_field_to, create_fields_to, fill_to, open_bytes, FillValue, NewField,
};
use lopdf::{dictionary, Document, Object, Stream};

fn one_page_pdf() -> Vec<u8> {
    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();
    let content_id = document.add_object(Stream::new(
        dictionary! {},
        b"BT /F1 12 Tf 72 720 Td (a page) Tj ET".to_vec(),
    ));
    let page_id = document.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "Contents" => content_id,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
    });
    document.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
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

fn write_source(dir: &Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).expect("fixture writes");
    path
}

fn new_field(name: &str, field_type: &str, options: &[&str]) -> NewField {
    NewField {
        name: name.to_string(),
        field_type: field_type.to_string(),
        page: 0,
        rect: [72.0, 700.0, 232.0, 724.0],
        required: true,
        options: options.iter().map(|option| option.to_string()).collect(),
        data: String::new(),
    }
}

fn create(source: &Path, target: &Path, field: &NewField) {
    create_field_to(source, target, field, |path| path.exists()).expect("field creation succeeds");
}

#[test]
fn a_created_text_field_is_a_real_acroform_field_that_can_be_filled_after_reopening() {
    let dir = tempfile::tempdir().expect("temp dir");
    let source_bytes = one_page_pdf();
    let source = write_source(dir.path(), "source.pdf", &source_bytes);
    let target = dir.path().join("created.pdf");

    create(&source, &target, &new_field("customer", "text", &[]));

    assert_eq!(
        std::fs::read(&source).expect("source readable"),
        source_bytes
    );
    let saved = std::fs::read(&target).expect("copy readable");
    let document = Document::load_mem(&saved).expect("copy opens");
    let catalog = document.catalog().expect("catalog");
    let form = catalog
        .get(b"AcroForm")
        .and_then(|object| match object {
            Object::Reference(id) => document.get_object(*id),
            other => Ok(other),
        })
        .and_then(Object::as_dict)
        .expect("the copy has an /AcroForm");
    assert!(
        form.get(b"Fields")
            .and_then(Object::as_array)
            .map(|fields| !fields.is_empty())
            .unwrap_or(false),
        "the new field must appear in /AcroForm /Fields"
    );

    let field = open_bytes(saved)
        .expect("the saved copy lists its fields")
        .field("customer")
        .expect("customer is listed")
        .clone();
    assert_eq!(field.field_type, "Tx");
    assert_ne!(field.flags & 2, 0, "required maps to /Ff bit 2");
    assert_eq!(field.rects, vec![[72.0, 700.0, 232.0, 724.0]]);
    assert_eq!(field.rect_pages, vec![Some(0)]);

    let filled = dir.path().join("filled.pdf");
    fill_to(
        &target,
        &filled,
        &[FillValue {
            name: "customer".to_string(),
            value: "Ada".to_string(),
        }],
        |path| path.exists(),
    )
    .expect("the reopened field can be filled");
    let reopened = open_bytes(std::fs::read(&filled).expect("filled readable")).expect("reopens");
    assert_eq!(
        reopened
            .field("customer")
            .and_then(|field| field.value.clone()),
        Some("Ada".to_string())
    );
}

#[test]
fn a_created_checkbox_and_radio_group_carry_their_appearance_states() {
    let dir = tempfile::tempdir().expect("temp dir");
    let source = write_source(dir.path(), "source.pdf", &one_page_pdf());

    let checkbox = dir.path().join("checkbox.pdf");
    create(&source, &checkbox, &new_field("agree", "checkbox", &[]));
    let field = open_bytes(std::fs::read(&checkbox).unwrap())
        .unwrap()
        .field("agree")
        .expect("checkbox listed")
        .clone();
    assert_eq!(field.field_type, "Btn");
    assert!(!field.radio);
    assert_eq!(field.states, vec!["Yes".to_string()]);
    assert_ne!(field.flags & 2, 0);

    let radio = dir.path().join("radio.pdf");
    create(
        &source,
        &radio,
        &new_field("color", "radio", &["red", "blue"]),
    );
    let field = open_bytes(std::fs::read(&radio).unwrap())
        .unwrap()
        .field("color")
        .expect("radio group listed")
        .clone();
    assert_eq!(field.field_type, "Btn");
    assert!(field.radio, "a radio group carries /Ff bit 16");
    assert_eq!(field.states, vec!["red".to_string(), "blue".to_string()]);
    assert_eq!(field.rects.len(), 2, "one widget per radio option");

    let filled = dir.path().join("radio-filled.pdf");
    fill_to(
        &radio,
        &filled,
        &[FillValue {
            name: "color".to_string(),
            value: "blue".to_string(),
        }],
        |path| path.exists(),
    )
    .expect("the radio group can be filled");
    let reopened = open_bytes(std::fs::read(&filled).unwrap()).unwrap();
    assert_eq!(
        reopened
            .field("color")
            .and_then(|field| field.value.clone()),
        Some("blue".to_string())
    );
}

#[test]
fn a_created_list_and_dropdown_carry_options_and_combo_flag() {
    let dir = tempfile::tempdir().expect("temp dir");
    let source = write_source(dir.path(), "source.pdf", &one_page_pdf());

    let list = dir.path().join("list.pdf");
    create(
        &source,
        &list,
        &new_field("pick", "list", &["alpha", "bravo"]),
    );
    let field = open_bytes(std::fs::read(&list).unwrap())
        .unwrap()
        .field("pick")
        .expect("list listed")
        .clone();
    assert_eq!(field.field_type, "Ch");
    assert_eq!(
        field.options,
        vec!["alpha".to_string(), "bravo".to_string()]
    );
    assert_eq!(field.flags & 262_144, 0, "a list box is not a combo");

    let dropdown = dir.path().join("dropdown.pdf");
    create(
        &source,
        &dropdown,
        &new_field("choose", "dropdown", &["one", "two"]),
    );
    let field = open_bytes(std::fs::read(&dropdown).unwrap())
        .unwrap()
        .field("choose")
        .expect("dropdown listed")
        .clone();
    assert_eq!(field.field_type, "Ch");
    assert_eq!(field.options, vec!["one".to_string(), "two".to_string()]);
    assert_ne!(field.flags & 262_144, 0, "a dropdown is a combo box");

    let filled = dir.path().join("dropdown-filled.pdf");
    fill_to(
        &dropdown,
        &filled,
        &[FillValue {
            name: "choose".to_string(),
            value: "two".to_string(),
        }],
        |path| path.exists(),
    )
    .expect("the dropdown can be filled");
    let reopened = open_bytes(std::fs::read(&filled).unwrap()).unwrap();
    assert_eq!(
        reopened
            .field("choose")
            .and_then(|field| field.value.clone()),
        Some("two".to_string())
    );
}

#[test]
fn a_created_signature_field_is_listed_and_not_fillable() {
    let dir = tempfile::tempdir().expect("temp dir");
    let source = write_source(dir.path(), "source.pdf", &one_page_pdf());
    let target = dir.path().join("signature.pdf");
    create(&source, &target, &new_field("signer", "signature", &[]));

    let field = open_bytes(std::fs::read(&target).unwrap())
        .unwrap()
        .field("signer")
        .expect("signature field listed")
        .clone();
    assert_eq!(field.field_type, "Sig");
    assert!(
        !field.is_fillable(),
        "a signature field is not filled as a value"
    );
    assert_ne!(field.flags & 2, 0);
}

#[test]
fn creating_a_field_preserves_an_existing_forms_fields_and_source_bytes() {
    let dir = tempfile::tempdir().expect("temp dir");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/form-radio-group.pdf");
    let source_bytes = std::fs::read(&fixture).expect("fixture readable");
    let source = dir.path().join("source.pdf");
    std::fs::write(&source, &source_bytes).unwrap();
    let target = dir.path().join("created.pdf");

    create(&source, &target, &new_field("added", "text", &[]));

    let saved = std::fs::read(&target).unwrap();
    assert!(
        saved.starts_with(&source_bytes),
        "the source bytes stay verbatim as the first revision"
    );
    let fields = open_bytes(saved).unwrap();
    assert!(
        fields.field("color").is_some(),
        "the document's existing radio group survives"
    );
    assert!(
        fields.field("added").is_some(),
        "the new field joins the existing /AcroForm /Fields"
    );
}

#[test]
fn an_invalid_field_is_refused_before_any_copy_is_written() {
    let dir = tempfile::tempdir().expect("temp dir");
    let source = write_source(dir.path(), "source.pdf", &one_page_pdf());

    let cases: Vec<(NewField, &str)> = vec![
        (new_field("", "text", &[]), "empty name"),
        (new_field("thing", "widget", &[]), "unknown type"),
        (new_field("pick", "list", &[]), "list without options"),
        (
            new_field("choose", "dropdown", &[]),
            "dropdown without options",
        ),
        (
            new_field("color", "radio", &["only"]),
            "radio with fewer than two options",
        ),
        (
            NewField {
                rect: [72.0, 700.0, 72.0, 724.0],
                ..new_field("zero", "text", &[])
            },
            "zero-width rect",
        ),
        (
            NewField {
                page: 3,
                ..new_field("far", "text", &[])
            },
            "page outside the document",
        ),
    ];

    for (index, (field, reason)) in cases.into_iter().enumerate() {
        let target = dir.path().join(format!("refused-{index}.pdf"));
        let error = create_field_to(&source, &target, &field, |path| path.exists())
            .expect_err(&format!("must refuse: {reason}"));
        assert!(!target.exists(), "{reason}: no copy may be written");
        assert!(
            !error.to_string().is_empty(),
            "{reason}: the refusal must carry a message"
        );
    }

    // A duplicate of a field the document already carries is refused too.
    let first = dir.path().join("first.pdf");
    create(&source, &first, &new_field("repeat", "text", &[]));
    let second = dir.path().join("second.pdf");
    create_field_to(&first, &second, &new_field("repeat", "text", &[]), |path| {
        path.exists()
    })
    .expect_err("a duplicate field name must be refused");
    assert!(!second.exists());
}

#[test]
fn several_fields_are_created_in_one_copy_and_all_read_back() {
    // Hand test 2026-12-27 Q4 option a: a form is several fields, saved together in one copy.
    let dir = tempfile::tempdir().expect("temp dir");
    let source = write_source(dir.path(), "source.pdf", &one_page_pdf());
    let target = dir.path().join("created.pdf");

    create_fields_to(
        &source,
        &target,
        &[
            new_field("first", "text", &[]),
            new_field("second", "text", &[]),
        ],
        |path| path.exists(),
    )
    .expect("two fields create");

    let saved = open_bytes(std::fs::read(&target).expect("copy readable")).expect("reopens");
    assert!(saved.field("first").is_some(), "first must be in the copy");
    assert!(
        saved.field("second").is_some(),
        "second must be in the copy"
    );
    // One sibling copy: source + created.
    assert_eq!(
        std::fs::read_dir(dir.path()).expect("dir").count(),
        2,
        "both fields must land in ONE copy"
    );
}

#[test]
fn a_created_field_prints_its_name_as_a_label_above_its_box() {
    // Hand test 2026-12-27 Q3 option a: the field name is a visible label on the page.
    let dir = tempfile::tempdir().expect("temp dir");
    let source = write_source(dir.path(), "source.pdf", &one_page_pdf());
    let target = dir.path().join("created.pdf");

    create(
        &source,
        &target,
        &new_field("Name of the people:", "text", &[]),
    );

    let saved = std::fs::read(&target).expect("copy readable");
    let document = Document::load_mem(&saved).expect("copy opens");
    let page = document
        .get_object(*document.get_pages().get(&1).expect("page 1 exists"))
        .and_then(Object::as_dict)
        .expect("page is a dictionary");
    let ids: Vec<lopdf::ObjectId> = page
        .get(b"Annots")
        .expect("page has annotations")
        .as_array()
        .expect("Annots is an array")
        .iter()
        .map(|item| item.as_reference().expect("annotation is a reference"))
        .collect();

    let mut label = false;
    let mut widget = false;
    for id in ids {
        let dict = document
            .get_object(id)
            .and_then(Object::as_dict)
            .expect("annotation is a dictionary");
        match dict.get(b"Subtype").and_then(Object::as_name).ok() {
            Some(name) if name == &b"FreeText"[..] => {
                let contents = dict
                    .get(b"Contents")
                    .and_then(Object::as_str)
                    .unwrap_or(b"");
                if contents == &b"Name of the people:"[..] {
                    label = true;
                    // Hand test 2026-12-27 round 3: labels rendered as "Nam" / "Choos".
                    // The label box must be wide enough for the measured text and draw it on
                    // one line, in a size the `/DA` also names.
                    let rect: Vec<f32> = dict
                        .get(b"Rect")
                        .expect("label Rect")
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|item| item.as_float().unwrap())
                        .collect();
                    let width = rect[2] - rect[0];
                    let height = rect[3] - rect[1];
                    let measured = document_reader_lib::editor::afm::text_width(
                        "Helvetica",
                        "Name of the people:",
                        10.0,
                    )
                    .expect("Helvetica measures the label");
                    assert!(
                        width >= measured + 2.0 * 2.0,
                        "label box {width} is narrower than the measured text {measured}"
                    );
                    assert!(
                        height >= 13.0,
                        "label box {height} is shorter than one 10pt line"
                    );

                    let stream_id = dict
                        .get(b"AP")
                        .and_then(Object::as_dict)
                        .and_then(|ap| ap.get(b"N"))
                        .and_then(Object::as_reference)
                        .expect("label appearance is a stream reference");
                    let stream = document
                        .get_object(stream_id)
                        .unwrap()
                        .as_stream()
                        .expect("label appearance resolves to a stream");
                    let drawn = lopdf::content::Content::decode(&stream.content).unwrap();
                    let tj: Vec<&lopdf::content::Operation> = drawn
                        .operations
                        .iter()
                        .filter(|operation| operation.operator == "Tj")
                        .collect();
                    assert_eq!(
                        tj.len(),
                        1,
                        "the label must be drawn as one line, not wrapped and cropped"
                    );
                    assert_eq!(
                        tj[0].operands[0].as_str().unwrap(),
                        &b"Name of the people:"[..],
                        "the whole field name must be drawn, not a truncated prefix"
                    );
                    let da = dict.get(b"DA").and_then(Object::as_str).unwrap();
                    assert!(
                        String::from_utf8_lossy(da).contains("10 Tf"),
                        "the label /DA must name the 10pt size it is drawn at, got {da:?}"
                    );
                }
            }
            Some(name) if name == &b"Widget"[..] => widget = true,
            _ => {}
        }
    }
    assert!(widget, "the field widget must still be on the page");
    assert!(label, "the field name must be printed as a FreeText label");
}
