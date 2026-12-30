//! P3.16.1 — the PDF/A-2b save, DocuPro's own standards check, and the HTML report.
//!
//! The save is the minimal conformance pass the design fixes (D4): XMP `/Metadata` declaring
//! PDF/A-2b, an sRGB `/OutputIntent` when missing, a trailer `/ID`, and the forbidden entries
//! dropped and named. The check is DocuPro's own six-rule list and says its font-embedding
//! limit as "not checked" rather than passing it (D5). The report is a self-contained HTML file
//! beside the document (D6). None of it edits the source.

use document_reader_lib::editor::pdfa::{
    build_report_html, check_in_bytes, conform_in_bytes, conform_to, export_report_to, PdfaCheck,
};
use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use std::path::{Path, PathBuf};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dr-p316-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

/// A one-page document with a Helvetica text operation and nothing else.
fn simple_pdf() -> Document {
    use lopdf::content::{Content, Operation};
    let mut document = Document::with_version("1.4");
    let pages_id = document.new_object_id();
    let font_id = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });
    let resources_id = document.add_object(dictionary! {
        "Font" => dictionary! { "F1" => font_id },
    });
    let content = Content {
        operations: vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 12.into()]),
            Operation::new("Td", vec![72.into(), 720.into()]),
            Operation::new("Tj", vec![Object::string_literal("Hello")]),
            Operation::new("ET", vec![]),
        ],
    };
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
            "Kids" => vec![Object::Reference(page_id)],
            "Count" => 1,
        }),
    );
    let catalog_id = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    document.trailer.set("Root", Object::Reference(catalog_id));
    document
}

/// A document carrying every forbidden entry the pass drops.
fn dirty_pdf() -> Document {
    let mut document = simple_pdf();
    let root_id = document
        .trailer
        .get(b"Root")
        .unwrap()
        .as_reference()
        .unwrap();
    let open_action = document.add_object(dictionary! {
        "S" => "JavaScript",
        "JS" => Object::string_literal("app.alert('hi')"),
    });
    let annot_action = document.add_object(dictionary! {
        "S" => "JavaScript",
        "JS" => Object::string_literal("this.print()"),
    });
    let names_id = document.add_object(dictionary! {
        "EmbeddedFiles" => dictionary! {
            "Names" => Object::Array(vec![]),
        },
    });
    let acro_id = document.add_object(dictionary! {
        "Fields" => Object::Array(vec![]),
        "NeedAppearances" => Object::Boolean(true),
    });
    let page_id = first_page_id(&document);
    let annot_id = document.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "Text",
        "Rect" => vec![0.into(), 0.into(), 10.into(), 10.into()],
        "A" => Object::Reference(annot_action),
    });
    if let Ok(Object::Dictionary(page)) = document.get_object_mut(page_id) {
        page.set("Annots", Object::Array(vec![Object::Reference(annot_id)]));
    }
    if let Ok(Object::Dictionary(catalog)) = document.get_object_mut(root_id) {
        catalog.set("OpenAction", Object::Reference(open_action));
        catalog.set("Names", Object::Reference(names_id));
        catalog.set("AcroForm", Object::Reference(acro_id));
    }
    document
}

fn first_page_id(document: &Document) -> ObjectId {
    let root = document
        .trailer
        .get(b"Root")
        .unwrap()
        .as_reference()
        .unwrap();
    let catalog = document.get_object(root).unwrap().as_dict().unwrap();
    let pages = catalog.get(b"Pages").unwrap().as_reference().unwrap();
    let pages = document.get_object(pages).unwrap().as_dict().unwrap();
    pages.get(b"Kids").unwrap().as_array().unwrap()[0]
        .as_reference()
        .unwrap()
}

fn catalog(document: &Document) -> &lopdf::Dictionary {
    let root = document
        .trailer
        .get(b"Root")
        .unwrap()
        .as_reference()
        .unwrap();
    document.get_object(root).unwrap().as_dict().unwrap()
}

fn save(document: &mut Document) -> Vec<u8> {
    let mut out = Vec::new();
    document.save_to(&mut out).unwrap();
    out
}

fn codes(check: &PdfaCheck) -> Vec<&str> {
    check.findings.iter().map(|f| f.code.as_str()).collect()
}

#[test]
fn a_plain_document_reports_the_missing_xmp_and_output_intent() {
    let bytes = save(&mut simple_pdf());
    let check = check_in_bytes(&bytes).unwrap();

    assert!(
        codes(&check).contains(&"PDFA_XMP"),
        "findings: {:?}",
        check.findings
    );
    assert!(
        codes(&check).contains(&"PDFA_OUTPUT_INTENT"),
        "findings: {:?}",
        check.findings
    );
    assert_eq!(check.standard, "PDF/A-2b");
    let xmp = check
        .findings
        .iter()
        .find(|f| f.code == "PDFA_XMP")
        .unwrap();
    assert!(xmp.object.contains("Metadata"), "object: {}", xmp.object);

    // Font embedding is named as not checked, never passed.
    let not_checked = check
        .not_checked
        .iter()
        .find(|item| item.code == "FONT_EMBEDDING")
        .expect("font embedding must be listed as not checked");
    assert!(
        not_checked.message.to_lowercase().contains("font"),
        "message: {}",
        not_checked.message
    );
    assert!(
        check.findings.iter().all(|f| f.code != "FONT_EMBEDDING"),
        "not checked must not be reported as a finding"
    );
}

#[test]
fn javascript_embedded_files_and_need_appearances_are_reported_by_code() {
    let bytes = save(&mut dirty_pdf());
    let check = check_in_bytes(&bytes).unwrap();

    let names = codes(&check);
    for code in [
        "PDFA_NO_JS",
        "PDFA_NO_EMBEDDED_FILES",
        "PDFA_NEED_APPEARANCES",
    ] {
        assert!(
            names.contains(&code),
            "missing {code} in {:?}",
            check.findings
        );
    }
    assert!(check.findings.iter().all(|f| !f.object.is_empty()));
    assert!(check.findings.iter().all(|f| !f.message.is_empty()));
}

#[test]
fn an_encrypted_document_is_reported_as_encrypted() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/encrypted-aes.pdf");
    let bytes = std::fs::read(&fixture).expect("encrypted fixture");
    let check = check_in_bytes(&bytes).unwrap();

    assert!(
        codes(&check).contains(&"PDFA_NO_ENCRYPTION"),
        "findings: {:?}",
        check.findings
    );
    // The remaining rules cannot be assessed without the password; the check says so rather
    // than reporting them as passes.
    assert!(!check.findings.is_empty());
}

#[test]
fn the_conformance_pass_adds_the_pdfa_entries_and_drops_the_forbidden_ones() {
    let source = save(&mut dirty_pdf());
    let (conformed, dropped) = conform_in_bytes(&source).unwrap();

    for expected in ["JavaScript", "embedded files", "/NeedAppearances"] {
        assert!(
            dropped.iter().any(|d| d.contains(expected)),
            "dropped: {:?}",
            dropped
        );
    }

    let reloaded = Document::load_mem(&conformed).unwrap();
    let cat = catalog(&reloaded);

    // XMP /Metadata stream naming PDF/A-2b, uncompressed and of /Type /Metadata.
    let metadata_id = cat
        .get(b"Metadata")
        .expect("catalog /Metadata")
        .as_reference()
        .expect("metadata is an indirect stream");
    let metadata = reloaded
        .get_object(metadata_id)
        .unwrap()
        .as_stream()
        .unwrap();
    assert_eq!(
        metadata.dict.get(b"Type").unwrap().as_name().unwrap(),
        b"Metadata"
    );
    assert!(
        metadata.dict.get(b"Filter").is_err(),
        "XMP must be uncompressed"
    );
    let xmp = String::from_utf8(metadata.content.clone()).unwrap();
    assert!(xmp.contains("http://www.aiim.org/pdfa/ns/id/"), "{xmp}");
    assert!(xmp.contains("<pdfaid:part>2</pdfaid:part>"), "{xmp}");
    assert!(
        xmp.contains("<pdfaid:conformance>B</pdfaid:conformance>"),
        "{xmp}"
    );

    // sRGB /OutputIntent.
    let intents = cat
        .get(b"OutputIntents")
        .expect("catalog /OutputIntents")
        .as_array()
        .unwrap();
    assert_eq!(intents.len(), 1);
    let intent = reloaded
        .get_object(intents[0].as_reference().unwrap())
        .unwrap()
        .as_dict()
        .unwrap();
    assert_eq!(intent.get(b"S").unwrap().as_name().unwrap(), b"GTS_PDFA1");
    assert_eq!(
        std::str::from_utf8(
            intent
                .get(b"OutputConditionIdentifier")
                .unwrap()
                .as_str()
                .unwrap()
        )
        .unwrap(),
        "sRGB"
    );

    // Trailer /ID with two entries.
    let ids = reloaded.trailer.get(b"ID").unwrap().as_array().unwrap();
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0].as_str().unwrap().len(), 32);

    // Forbidden entries are gone from the reloaded copy.
    assert!(
        cat.get(b"OpenAction").is_err(),
        "OpenAction JavaScript survived"
    );
    assert!(
        cat.get(b"Names").is_err(),
        "embedded-files names tree survived"
    );
    let acro = cat
        .get(b"AcroForm")
        .expect("AcroForm stays")
        .as_reference()
        .unwrap();
    let acro = reloaded.get_object(acro).unwrap().as_dict().unwrap();
    assert!(acro.get(b"NeedAppearances").is_err());
    let page_id = first_page_id(&reloaded);
    let page = reloaded.get_object(page_id).unwrap().as_dict().unwrap();
    let annots = page.get(b"Annots").unwrap().as_array().unwrap();
    let annot = reloaded
        .get_object(annots[0].as_reference().unwrap())
        .unwrap()
        .as_dict()
        .unwrap();
    assert!(annot.get(b"A").is_err(), "annotation JavaScript survived");

    // The written copy passes DocuPro's own checks.
    let check = check_in_bytes(&conformed).unwrap();
    assert!(
        check.findings.is_empty(),
        "conformed copy still has findings: {:?}",
        check.findings
    );
    assert!(check.not_checked.iter().any(|i| i.code == "FONT_EMBEDDING"));
}

#[test]
fn a_clean_document_is_still_written_as_a_copy_with_nothing_dropped() {
    let source = save(&mut simple_pdf());
    let (conformed, dropped) = conform_in_bytes(&source).unwrap();
    assert!(dropped.is_empty(), "dropped: {:?}", dropped);
    assert_ne!(conformed, source);
    let check = check_in_bytes(&conformed).unwrap();
    assert!(check.findings.is_empty(), "{:?}", check.findings);
}

#[test]
fn conform_to_writes_a_new_sibling_copy_and_leaves_the_source_untouched() {
    let dir = temp_dir("copy");
    let source_path = dir.join("book.pdf");
    let source_bytes = save(&mut simple_pdf());
    std::fs::write(&source_path, &source_bytes).unwrap();

    let target_path = dir.join("book (edited 1).pdf");
    let outcome = conform_to(&source_path, &target_path, |candidate| candidate.exists()).unwrap();

    assert_eq!(outcome.path, target_path.to_string_lossy());
    assert_eq!(outcome.standard, "PDF/A-2b");
    assert!(target_path.exists());
    assert_eq!(
        std::fs::read(&source_path).unwrap(),
        source_bytes,
        "the source must never be written"
    );
    let copied = std::fs::read(&target_path).unwrap();
    let check = check_in_bytes(&copied).unwrap();
    assert!(check.findings.is_empty(), "{:?}", check.findings);

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_report_is_self_contained_and_states_its_limits() {
    let bytes = save(&mut dirty_pdf());
    let check = check_in_bytes(&bytes).unwrap();
    let html = build_report_html(&check, "book.pdf", 1_700_000_000);

    assert!(html.contains("<!DOCTYPE html>"));
    assert!(html.contains("book.pdf"));
    assert!(html.contains("PDF/A-2b"));
    assert!(html.contains("PDFA_NO_JS"));
    assert!(html.contains("FONT_EMBEDDING"));
    assert!(
        html.contains("These are DocuPro's own checks, not veraPDF and not a certification."),
        "the limits sentence must be verbatim"
    );
    assert!(!html.contains("<script"), "no scripts in the report");
    assert!(
        !html.contains("src="),
        "no external resources in the report"
    );
    assert!(!html.contains("href="), "no links in the report");
}

#[test]
fn export_report_writes_beside_the_document_without_overwriting() {
    let dir = temp_dir("report");
    let source_path = dir.join("book.pdf");
    std::fs::write(&source_path, save(&mut simple_pdf())).unwrap();

    let first =
        export_report_to(&source_path, 1_700_000_000, |candidate| candidate.exists()).unwrap();
    let first_path = PathBuf::from(&first.path);
    assert_eq!(first_path.parent(), Some(dir.as_path()));
    assert!(first_path.exists());
    assert!(first_path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .contains("PDFA report"));

    // A second export must not clobber the first.
    let second =
        export_report_to(&source_path, 1_700_000_001, |candidate| candidate.exists()).unwrap();
    assert_ne!(second.path, first.path);
    assert!(PathBuf::from(&second.path).exists());

    std::fs::remove_dir_all(&dir).ok();
}
