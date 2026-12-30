//! P3.16.3 — Compare files.
//!
//! The compare reads two documents and diffs them page by page: pages added, removed or
//! reordered (by per-page text hash), changed text runs with their before/after text, and
//! annotations added or removed on a page (design D8/D9). Compare writes nothing: neither
//! document, nor the library, nor the directory they sit in changes.

use std::path::PathBuf;

use document_reader_lib::editor::compare::{
    compare_files, compare_in_bytes, AnnotationDiff, CompareResult, PageDiffKind, TextChange,
};
use document_reader_lib::model::{Annotation, AnnotationKind};
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dr-p316-compare-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

/// A PDF whose pages carry the given text runs, one `Tj` per run.
fn pdf_with_pages(pages: &[&[&str]]) -> Document {
    let mut document = Document::with_version("1.4");
    let pages_id = document.new_object_id();
    let font_id = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });
    let mut page_ids = Vec::new();
    for runs in pages {
        let mut operations = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 12.into()]),
            Operation::new("Td", vec![72.into(), 720.into()]),
        ];
        for (index, text) in runs.iter().enumerate() {
            if index > 0 {
                operations.push(Operation::new("Td", vec![0.into(), (-20).into()]));
            }
            operations.push(Operation::new("Tj", vec![Object::string_literal(*text)]));
        }
        operations.push(Operation::new("ET", vec![]));
        let content = Content { operations };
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
            "Count" => page_ids.len() as i64,
        }),
    );
    let catalog_id = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    document.trailer.set("Root", Object::Reference(catalog_id));
    document
}

fn pdf_bytes(pages: &[&[&str]]) -> Vec<u8> {
    let mut out = Vec::new();
    pdf_with_pages(pages).save_to(&mut out).unwrap();
    out
}

fn compare(
    left: &[&[&str]],
    left_annotations: &[Annotation],
    right: &[&[&str]],
    right_annotations: &[Annotation],
) -> CompareResult {
    compare_in_bytes(
        &pdf_bytes(left),
        left_annotations,
        &pdf_bytes(right),
        right_annotations,
    )
    .expect("compare succeeds")
}

fn note(id: &str, page: u32, text: &str) -> Annotation {
    Annotation {
        id: id.to_string(),
        document_id: "doc".to_string(),
        page,
        kind: AnnotationKind::Note,
        data: serde_json::json!({"v": 1, "point": [20.0, 600.0]}).to_string(),
        text: Some(text.to_string()),
        created_at: 1_700_000_000,
        modified_at: 1_700_000_000,
    }
}

#[test]
fn identical_documents_report_no_differences() {
    let result = compare(&[&["Alpha"], &["Beta"]], &[], &[&["Alpha"], &["Beta"]], &[]);
    assert_eq!(result.left_pages, 2);
    assert_eq!(result.right_pages, 2);
    assert!(
        result.differences.is_empty(),
        "identical documents must report no differences: {:?}",
        result.differences
    );
}

#[test]
fn pages_added_and_removed_are_listed_by_page() {
    let added = compare(
        &[&["Alpha"], &["Beta"]],
        &[],
        &[&["Alpha"], &["Beta"], &["Gamma"]],
        &[],
    );
    assert_eq!(added.differences.len(), 1);
    let row = &added.differences[0];
    assert_eq!(row.kind, PageDiffKind::Added);
    assert_eq!(row.other_page, Some(3));
    assert_eq!(row.page, 2);

    let removed = compare(
        &[&["Alpha"], &["Beta"], &["Gamma"]],
        &[],
        &[&["Alpha"], &["Beta"]],
        &[],
    );
    assert_eq!(removed.differences.len(), 1);
    let row = &removed.differences[0];
    assert_eq!(row.kind, PageDiffKind::Removed);
    assert_eq!(row.page, 3);
    assert_eq!(row.other_page, None);
}

#[test]
fn reordered_pages_are_reported_by_text_hash() {
    let result = compare(
        &[&["Alpha"], &["Beta"], &["Gamma"]],
        &[],
        &[&["Beta"], &["Alpha"], &["Gamma"]],
        &[],
    );
    assert_eq!(result.differences.len(), 2, "{:?}", result.differences);
    assert_eq!(result.differences[0].kind, PageDiffKind::Reordered);
    assert_eq!(result.differences[0].page, 1);
    assert_eq!(result.differences[0].other_page, Some(2));
    assert_eq!(result.differences[1].kind, PageDiffKind::Reordered);
    assert_eq!(result.differences[1].page, 2);
    assert_eq!(result.differences[1].other_page, Some(1));
}

#[test]
fn changed_text_runs_list_before_and_after() {
    let result = compare(&[&["Hello", "world"]], &[], &[&["Hello", "there"]], &[]);
    assert_eq!(result.differences.len(), 1, "{:?}", result.differences);
    let row = &result.differences[0];
    assert_eq!(row.kind, PageDiffKind::Changed);
    assert_eq!(row.page, 1);
    assert_eq!(row.other_page, Some(1));
    assert_eq!(
        row.text_changes,
        vec![TextChange {
            before: "world".to_string(),
            after: "there".to_string(),
        }]
    );
    assert!(row.annotations_added.is_empty());
    assert!(row.annotations_removed.is_empty());
}

#[test]
fn annotations_added_and_removed_are_listed_per_page() {
    let left = vec![
        note("left-keep", 0, "Keep me"),
        note("left-only", 0, "Left only"),
        note("left-page-two", 1, "On the removed page"),
    ];
    let right = vec![
        note("right-keep", 0, "Keep me"),
        note("right-only", 0, "Right only"),
    ];
    let result = compare(&[&["Alpha"], &["Beta"]], &left, &[&["Alpha"]], &right);
    let page_one = result
        .differences
        .iter()
        .find(|row| row.page == 1)
        .expect("page one changed");
    assert_eq!(page_one.kind, PageDiffKind::Changed);
    assert_eq!(
        page_one.annotations_added,
        vec![AnnotationDiff {
            id: "right-only".to_string(),
            kind: "note".to_string(),
            text: "Right only".to_string(),
        }]
    );
    assert_eq!(
        page_one.annotations_removed,
        vec![AnnotationDiff {
            id: "left-only".to_string(),
            kind: "note".to_string(),
            text: "Left only".to_string(),
        }]
    );
    let page_two = result
        .differences
        .iter()
        .find(|row| row.page == 2)
        .expect("removed page listed");
    assert_eq!(page_two.kind, PageDiffKind::Removed);
    assert_eq!(
        page_two.annotations_removed,
        vec![AnnotationDiff {
            id: "left-page-two".to_string(),
            kind: "note".to_string(),
            text: "On the removed page".to_string(),
        }]
    );
}

#[test]
fn comparing_writes_nothing_and_leaves_both_files_untouched() {
    let dir = temp_dir("readonly");
    let left = dir.join("left.pdf");
    let right = dir.join("right.pdf");
    let left_bytes = pdf_bytes(&[&["Alpha"], &["Beta"]]);
    let right_bytes = pdf_bytes(&[&["Alpha"], &["Gamma"]]);
    std::fs::write(&left, &left_bytes).unwrap();
    std::fs::write(&right, &right_bytes).unwrap();

    let result = compare_files(&left, &[], &right, &[]).expect("compare reads both files");
    assert!(!result.differences.is_empty());

    assert_eq!(
        std::fs::read(&left).unwrap(),
        left_bytes,
        "the left document must not change"
    );
    assert_eq!(
        std::fs::read(&right).unwrap(),
        right_bytes,
        "the right document must not change"
    );
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec!["left.pdf".to_string(), "right.pdf".to_string()],
        "compare must not write a sibling or any other file"
    );
}
