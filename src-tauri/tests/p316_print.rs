//! P3.16.2 — the comment summary and the OS print verb.
//!
//! Printing comments writes a new sibling copy whose existing pages are followed by summary
//! pages — author, date, page, type and text, one section per page the comment sits on — and
//! hands that copy to the print verb (design D7/D10). The source is never a write target, and
//! no raster print pipeline is involved.

use std::cell::RefCell;
use std::path::PathBuf;

use document_reader_lib::editor::comment_summary::{print_comments_to, summary_sections};
use document_reader_lib::model::{Annotation, AnnotationKind};
use lopdf::{dictionary, Document, Object, Stream};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dr-p316-print-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn two_page_pdf() -> Vec<u8> {
    use lopdf::content::{Content, Operation};
    let mut document = Document::with_version("1.4");
    let pages_id = document.new_object_id();
    let font_id = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });
    let mut page_ids = Vec::new();
    for text in ["First page", "Second page"] {
        let content = Content {
            operations: vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec!["F1".into(), 12.into()]),
                Operation::new("Td", vec![72.into(), 720.into()]),
                Operation::new("Tj", vec![Object::string_literal(text)]),
                Operation::new("ET", vec![]),
            ],
        };
        let content_id =
            document.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Contents" => content_id,
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font_id } },
        });
        page_ids.push(page_id);
    }
    document.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => page_ids.iter().map(|id| Object::Reference(*id)).collect::<Vec<_>>(),
            "Count" => 2,
        }),
    );
    let catalog_id = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    document.trailer.set("Root", Object::Reference(catalog_id));
    let mut out = Vec::new();
    document.save_to(&mut out).unwrap();
    out
}

fn comment(
    id: &str,
    page: u32,
    kind: AnnotationKind,
    author: Option<&str>,
    text: Option<&str>,
    at: i64,
) -> Annotation {
    let mut blob = serde_json::json!({"v": 2, "rect": [20.0, 600.0, 120.0, 620.0]});
    if let Some(author) = author {
        blob["author"] = serde_json::Value::String(author.to_string());
    }
    Annotation {
        id: id.to_string(),
        document_id: "doc".to_string(),
        page,
        kind,
        data: blob.to_string(),
        text: text.map(str::to_string),
        created_at: at,
        modified_at: at,
    }
}

fn page_text(document: &Document, page_number: u32) -> String {
    let pages = document.get_pages();
    let page_id = pages.get(&page_number).expect("page exists");
    let bytes = document.get_page_content(*page_id);
    let content = lopdf::content::Content::decode(&bytes).expect("content decodes");
    let mut out = Vec::new();
    for operation in content.operations {
        if operation.operator != "Tj" && operation.operator != "TJ" {
            continue;
        }
        for operand in operation.operands {
            match operand {
                Object::String(bytes, _) => out.extend_from_slice(&bytes),
                Object::Array(items) => {
                    for item in items {
                        if let Object::String(bytes, _) = item {
                            out.extend_from_slice(&bytes);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[test]
fn printing_comments_appends_summary_pages_and_hands_the_copy_to_the_print_verb() {
    let dir = temp_dir("summary");
    let source = dir.join("report.pdf");
    let original = two_page_pdf();
    std::fs::write(&source, &original).unwrap();

    let comments = vec![
        comment(
            "a1",
            0,
            AnnotationKind::Note,
            Some("Dana"),
            Some("Please fix this passage"),
            1_700_000_000,
        ),
        comment(
            "a2",
            1,
            AnnotationKind::FreeText(document_reader_lib::model::FreeTextMode::Typewriter),
            None,
            Some("Second comment on page two"),
            1_700_100_000,
        ),
    ];

    let target = dir.join("report (edited 1).pdf");
    let opened: RefCell<Option<PathBuf>> = RefCell::new(None);
    let outcome = print_comments_to(
        &source,
        &target,
        &comments,
        1_700_200_000,
        |candidate| candidate.exists(),
        |path| {
            *opened.borrow_mut() = Some(path.to_path_buf());
            Ok(())
        },
    )
    .expect("printing comments succeeds");

    assert_eq!(outcome.path, target.to_string_lossy());
    assert_eq!(outcome.comments, 2);
    assert!(
        outcome.summary_pages >= 1,
        "summary pages: {}",
        outcome.summary_pages
    );
    assert_eq!(
        opened.borrow().as_deref(),
        Some(target.as_path()),
        "the printed copy is the copy handed to the print verb"
    );
    assert_eq!(
        std::fs::read(&source).unwrap(),
        original,
        "the source document is never a write target"
    );

    let written = std::fs::read(&target).unwrap();
    let document = Document::load_mem(&written).unwrap();
    assert_eq!(
        document.get_pages().len(),
        2 + outcome.summary_pages,
        "the original pages are followed by the summary pages"
    );
    assert!(page_text(&document, 1).contains("First page"));
    assert!(page_text(&document, 2).contains("Second page"));

    let summary: String = (3..=(2 + outcome.summary_pages as u32))
        .map(|page| page_text(&document, page))
        .collect();
    for expected in [
        "Page 1",
        "Page 2",
        "Dana",
        "Please fix this passage",
        "Second comment on page two",
        "Note",
        "Typewriter",
        "Unknown",
        "2023-11-14",
    ] {
        assert!(
            summary.contains(expected),
            "summary does not contain {expected:?}: {summary}"
        );
    }
}

#[test]
fn a_document_with_no_comment_text_still_gets_a_summary_page() {
    let dir = temp_dir("empty");
    let source = dir.join("plain.pdf");
    std::fs::write(&source, two_page_pdf()).unwrap();

    let annotations = vec![
        comment("a1", 0, AnnotationKind::Highlight, None, None, 1),
        comment("a2", 0, AnnotationKind::Note, Some("Dana"), Some("   "), 2),
    ];
    let target = dir.join("plain (edited 1).pdf");
    let opened: RefCell<Option<PathBuf>> = RefCell::new(None);
    let outcome = print_comments_to(
        &source,
        &target,
        &annotations,
        1_700_000_000,
        |candidate| candidate.exists(),
        |path| {
            *opened.borrow_mut() = Some(path.to_path_buf());
            Ok(())
        },
    )
    .expect("printing comments succeeds");

    assert_eq!(outcome.comments, 0);
    assert_eq!(outcome.summary_pages, 1);
    assert_eq!(opened.borrow().as_deref(), Some(target.as_path()));

    let document = Document::load_mem(&std::fs::read(&target).unwrap()).unwrap();
    assert_eq!(document.get_pages().len(), 3);
    let summary = page_text(&document, 3);
    assert!(
        summary.contains("No comments"),
        "an empty summary says so: {summary}"
    );
}

#[test]
fn summary_sections_group_comments_by_page_and_name_author_kind_and_text() {
    let annotations = vec![
        comment(
            "late",
            1,
            AnnotationKind::Note,
            Some("Rowan"),
            Some("Second page comment"),
            200,
        ),
        comment(
            "second",
            0,
            AnnotationKind::Highlight,
            None,
            Some("Second on page one"),
            100,
        ),
        comment(
            "first",
            0,
            AnnotationKind::Note,
            Some("Dana"),
            Some("First on page one"),
            50,
        ),
        comment("no-text", 0, AnnotationKind::Ink, None, None, 10),
    ];

    let sections = summary_sections(&annotations);
    assert_eq!(sections.len(), 2);
    assert_eq!(sections[0].page, 1);
    assert_eq!(sections[0].comments.len(), 2);
    assert_eq!(sections[0].comments[0].text, "First on page one");
    assert_eq!(sections[0].comments[0].author, "Dana");
    assert_eq!(sections[0].comments[0].kind, "Note");
    assert_eq!(sections[0].comments[1].text, "Second on page one");
    assert_eq!(sections[0].comments[1].author, "Unknown");
    assert_eq!(sections[0].comments[1].kind, "Highlight");
    assert_eq!(sections[1].page, 2);
    assert_eq!(sections[1].comments.len(), 1);
    assert_eq!(sections[1].comments[0].text, "Second page comment");
    assert_eq!(sections[1].comments[0].author, "Rowan");
    assert_eq!(sections[1].comments[0].kind, "Note");
}
