//! P3.12.5 — FDF form-data import and export (design D6).
//!
//! FDF is the Adobe form-data container (`%FDF-1.2`), added beside XFDF (which stays supported).
//! The tests drive the real writer twice where the claim is end-to-end: a value filled into a
//! document leaves through `export_fdf`, comes back through `parse_fdf`, and fills a *fresh*
//! copy — a parser-only test would pass while export and the fill path disagreed about field
//! names or values.

use std::collections::BTreeMap;
use std::path::Path;

use document_reader_lib::editor::forms::{
    create_field_to, exportable_values, fill_to, open_bytes, plan_fill_from_values, FillValue,
    NewField,
};
use document_reader_lib::editor::xfdf::form_data;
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

fn new_field(name: &str, field_type: &str, options: &[&str]) -> NewField {
    NewField {
        name: name.to_string(),
        field_type: field_type.to_string(),
        page: 0,
        rect: [72.0, 700.0, 232.0, 724.0],
        required: false,
        options: options.iter().map(|option| option.to_string()).collect(),
        data: String::new(),
    }
}

fn create(source: &Path, target: &Path, field: &NewField) {
    create_field_to(source, target, field, |path| path.exists()).expect("field creation succeeds");
}

fn fill(source: &Path, target: &Path, values: &[(&str, &str)]) {
    let fills: Vec<FillValue> = values
        .iter()
        .map(|(name, value)| FillValue {
            name: name.to_string(),
            value: value.to_string(),
        })
        .collect();
    fill_to(source, target, &fills, |path| path.exists()).expect("fill succeeds");
}

fn values_map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

#[test]
fn a_field_value_round_trips_through_fdf_export_and_parse() {
    let values = values_map(&[("agree", "Yes"), ("name", "Ada Lovelace")]);

    let exported = form_data::export_fdf(&values).expect("export");
    assert!(
        exported.starts_with("%FDF-"),
        "the exported bytes must carry the FDF header: {exported:?}"
    );
    assert!(
        exported.contains("/Fields"),
        "an FDF document carries its form values under /Fields: {exported:?}"
    );

    let (parsed, mut report) = form_data::parse_fdf(&exported).expect("the export must re-parse");
    let back = form_data::values(&parsed, &mut report);

    assert_eq!(back, values, "export then parse must be the identity");
    assert_eq!(report.imported, 2);
    assert_eq!(report.collapsed_duplicates, 0);
    assert_eq!(report.skipped_nameless, 0);
}

#[test]
fn values_with_parentheses_backslashes_and_unicode_survive_the_fdf_round_trip() {
    let values = values_map(&[
        ("punct", r"Ada (Lovelace) \ Jr."),
        ("lines", "line one\nline two\ttabbed"),
        ("unicode", "ÄÖÜ — naïve"),
    ]);

    let exported = form_data::export_fdf(&values).expect("export");
    let (parsed, mut report) = form_data::parse_fdf(&exported).expect("parse");
    let back = form_data::values(&parsed, &mut report);

    assert_eq!(
        back, values,
        "delimiters inside a value must be escaped on export and unescaped on parse, and \
         non-ASCII text must survive the container"
    );
}

#[test]
fn an_xfdf_document_is_refused_by_the_fdf_parser_and_named_as_xfdf() {
    let xml = r#"<?xml version="1.0"?><xfdf xmlns="http://ns.adobe.com/xfdf/"><fields/></xfdf>"#;

    let error = form_data::parse_fdf(xml).expect_err("an XML document is not FDF");
    let message = error.to_string();
    assert!(
        message.contains("XFDF"),
        "a refusal must name the format that does match, or the user holding an XFDF file is \
         left with a dead end: {message}"
    );
    assert_eq!(
        form_data::parse_fdf("")
            .expect_err("empty input is not FDF")
            .code(),
        "OTHER"
    );
}

#[test]
fn a_fieldless_or_truncated_fdf_is_refused_rather_than_read_as_empty() {
    let no_fields =
        "%FDF-1.2\n1 0 obj\n<< /FDF << >> >>\nendobj\ntrailer\n<< /Root 1 0 R >>\n%%EOF";
    let error = form_data::parse_fdf(no_fields).expect_err("an FDF with no /Fields is refused");
    assert!(
        error.to_string().contains("FDF"),
        "the refusal must name the format it tried to read: {error}"
    );

    let truncated = "%FDF-1.2\n1 0 obj\n<< /FDF << /Fields [ << /T (name) /V (Ada";
    assert!(
        form_data::parse_fdf(truncated).is_err(),
        "a truncated FDF must be an error, not a partial import"
    );
}

#[test]
fn an_fdf_with_indirect_field_objects_and_hex_strings_is_read() {
    // Acrobat writes one indirect object per field and encodes text that is not plain ASCII as
    // a hex UTF-16BE string. A reader that only understands inline ASCII dictionaries drops
    // the whole file.
    let fdf = "%FDF-1.2\n\
        1 0 obj\n<< /FDF << /Fields [ 2 0 R 3 0 R ] >> >>\nendobj\n\
        2 0 obj\n<< /T (agree) /V /Yes >>\nendobj\n\
        3 0 obj\n<< /T <6E616D65> /V <FEFF0041006400610020004200F6> >>\nendobj\n\
        trailer\n<< /Root 1 0 R >>\n%%EOF\n";

    let (parsed, mut report) = form_data::parse_fdf(fdf).expect("indirect fields parse");
    let values = form_data::values(&parsed, &mut report);

    assert_eq!(
        values.get("agree").map(String::as_str),
        Some("Yes"),
        "a name object value must read as its text"
    );
    assert_eq!(
        values.get("name").map(String::as_str),
        Some("Ada Bö"),
        "a hex string with a UTF-16BE BOM must decode to text"
    );
}

#[test]
fn duplicate_names_collapse_to_the_last_value_and_are_counted() {
    // Acrobat writes one FDF field entry per widget in a radio group, all naming the same field.
    // Last wins, and the collapse is counted rather than hidden.
    let fdf = "%FDF-1.2\n1 0 obj\n<< /FDF << /Fields [ \
        << /T (choice) /V (Off) >> << /T (choice) /V (On) >> \
        ] >> >>\nendobj\ntrailer\n<< /Root 1 0 R >>\n%%EOF";

    let (parsed, mut report) = form_data::parse_fdf(fdf).expect("parse");
    let values = form_data::values(&parsed, &mut report);

    assert_eq!(values.get("choice").map(String::as_str), Some("On"));
    assert_eq!(report.collapsed_duplicates, 1);
    assert_eq!(report.imported, 1);
}

#[test]
fn a_field_with_no_name_is_counted_rather_than_dropped_silently() {
    let fdf = "%FDF-1.2\n1 0 obj\n<< /FDF << /Fields [ << /V (orphan) >> ] >> >>\nendobj\n\
        trailer\n<< /Root 1 0 R >>\n%%EOF";

    let (parsed, report) = form_data::parse_fdf(fdf).expect("parse");

    assert!(parsed.is_empty());
    assert_eq!(report.skipped_nameless, 1);
}

#[test]
fn a_filled_value_survives_export_to_fdf_and_a_fill_of_a_fresh_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    let blank = dir.path().join("blank.pdf");
    std::fs::write(&blank, one_page_pdf()).expect("write");

    let with_field = dir.path().join("with-field.pdf");
    create(&blank, &with_field, &new_field("given", "text", &[]));

    let first = dir.path().join("first.pdf");
    fill(&with_field, &first, &[("given", "Ada")]);

    // Read the value back out of the *saved* file, so it is the value that persisted rather
    // than the one that was requested.
    let saved_bytes = std::fs::read(&first).expect("read");
    let saved = open_bytes(saved_bytes).expect("reopen");
    let values = exportable_values(&saved);
    assert_eq!(values.get("given").map(String::as_str), Some("Ada"));

    let fdf = form_data::export_fdf(&values).expect("export");

    let (parsed, mut report) = form_data::parse_fdf(&fdf).expect("parse");
    let reimported = form_data::values(&parsed, &mut report);
    let fill_values: Vec<FillValue> = reimported
        .iter()
        .map(|(name, value)| FillValue {
            name: name.clone(),
            value: value.clone(),
        })
        .collect();

    let second = dir.path().join("second.pdf");
    fill_to(&with_field, &second, &fill_values, |path| path.exists())
        .expect("the re-imported values fill");

    let refilled = open_bytes(std::fs::read(&second).expect("read")).expect("reopen the copy");
    assert_eq!(
        refilled
            .field("given")
            .and_then(|field| field.value.clone()),
        Some("Ada".to_string()),
        "the value must survive leave, export, import and refill — not merely parse"
    );
}

#[test]
fn a_checkbox_and_a_choice_value_round_trip_through_fdf_and_refill() {
    let dir = tempfile::tempdir().expect("temp dir");
    let blank = dir.path().join("blank.pdf");
    std::fs::write(&blank, one_page_pdf()).expect("write");

    let with_agree = dir.path().join("agree.pdf");
    create(&blank, &with_agree, &new_field("agree", "checkbox", &[]));
    let with_pick = dir.path().join("pick.pdf");
    create(
        &with_agree,
        &with_pick,
        &new_field("pick", "dropdown", &["alpha", "bravo"]),
    );

    let first = dir.path().join("first.pdf");
    fill(&with_pick, &first, &[("agree", "Yes"), ("pick", "bravo")]);

    let form = open_bytes(std::fs::read(&first).expect("read")).expect("reopen");
    let values = exportable_values(&form);
    assert_eq!(values.get("agree").map(String::as_str), Some("Yes"));
    assert_eq!(values.get("pick").map(String::as_str), Some("bravo"));

    let fdf = form_data::export_fdf(&values).expect("export");
    let (parsed, mut report) = form_data::parse_fdf(&fdf).expect("parse");
    let reimported = form_data::values(&parsed, &mut report);
    assert_eq!(reimported, values);

    let (fills, skipped) = plan_fill_from_values(&form, &reimported);
    assert_eq!(
        skipped, 0,
        "every exported field is a fillable field of this form"
    );
    assert_eq!(fills.len(), 2);

    let second = dir.path().join("second.pdf");
    fill_to(&with_pick, &second, &fills, |path| path.exists()).expect("refill");
    let refilled = open_bytes(std::fs::read(&second).expect("read")).expect("reopen");
    assert_eq!(
        refilled
            .field("agree")
            .and_then(|field| field.value.clone()),
        Some("Yes".to_string())
    );
    assert_eq!(
        refilled.field("pick").and_then(|field| field.value.clone()),
        Some("bravo".to_string())
    );
}

#[test]
fn an_import_plan_selects_only_fillable_fields_and_counts_the_rest() {
    let dir = tempfile::tempdir().expect("temp dir");
    let blank = dir.path().join("blank.pdf");
    std::fs::write(&blank, one_page_pdf()).expect("write");

    let with_text = dir.path().join("text.pdf");
    create(&blank, &with_text, &new_field("given", "text", &[]));
    let with_sig = dir.path().join("sig.pdf");
    create(
        &with_text,
        &with_sig,
        &new_field("sign_here", "signature", &[]),
    );

    let form = open_bytes(std::fs::read(&with_sig).expect("read")).expect("open form");
    let values = values_map(&[
        ("given", "Ada"),
        ("sign_here", "Ada"),
        ("not_in_this_document", "ignored"),
    ]);

    let (fills, skipped) = plan_fill_from_values(&form, &values);

    assert_eq!(
        fills,
        vec![FillValue {
            name: "given".to_string(),
            value: "Ada".to_string(),
        }],
        "only the value naming a fillable field may be planned"
    );
    assert_eq!(
        skipped, 2,
        "the signature field (not fillable) and the unknown name must both be counted"
    );
}

#[test]
fn exporting_a_blank_form_collects_no_values() {
    let dir = tempfile::tempdir().expect("temp dir");
    let blank = dir.path().join("blank.pdf");
    std::fs::write(&blank, one_page_pdf()).expect("write");

    let with_text = dir.path().join("text.pdf");
    create(&blank, &with_text, &new_field("given", "text", &[]));

    let form = open_bytes(std::fs::read(&with_text).expect("read")).expect("open form");
    let values = exportable_values(&form);
    assert!(
        values.is_empty(),
        "an unfilled field exports nothing: {values:?}"
    );

    let fdf = form_data::export_fdf(&values).expect("an empty export is still a valid FDF");
    let (parsed, mut report) = form_data::parse_fdf(&fdf).expect("parse");
    assert!(form_data::values(&parsed, &mut report).is_empty());
}
