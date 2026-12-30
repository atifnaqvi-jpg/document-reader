//! P3.15.1 — the tags tree.
//!
//! Reads a document's `/StructTreeRoot` as the accessibility panel shows it: the tree of
//! structure elements with each node's role, alternate text and a text preview, the content
//! (page + MCID) a node owns, and the reading-order position of each leaf text-bearing node.
//! A document with no structure tree says so rather than inventing one.

use document_reader_lib::editor::accessibility::{
    autotag_in_bytes, autotag_to, move_node_in_bytes, read_tree, reorder_to, MoveDirection,
    NodeContent,
};
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};
use std::path::PathBuf;

fn page_body(operations: Vec<Operation>) -> Stream {
    Stream::new(dictionary! {}, Content { operations }.encode().unwrap())
}

/// Three MCID-tagged runs on one page: a heading, a paragraph and a figure's content.
fn tagged_document() -> Document {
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
    let content_id = document.add_object(page_body(vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec!["F1".into(), 12.into()]),
        Operation::new(
            "BDC",
            vec!["P".into(), Object::Dictionary(dictionary! { "MCID" => 0 })],
        ),
        Operation::new("Td", vec![72.into(), 700.into()]),
        Operation::new("Tj", vec![Object::string_literal("Title")]),
        Operation::new("EMC", vec![]),
        Operation::new(
            "BDC",
            vec!["P".into(), Object::Dictionary(dictionary! { "MCID" => 1 })],
        ),
        Operation::new("Td", vec![0.into(), (-30).into()]),
        Operation::new("Tj", vec![Object::string_literal("Body text")]),
        Operation::new("EMC", vec![]),
        Operation::new(
            "BDC",
            vec!["P".into(), Object::Dictionary(dictionary! { "MCID" => 2 })],
        ),
        Operation::new("Td", vec![0.into(), (-30).into()]),
        Operation::new("Tj", vec![Object::string_literal("Graphic")]),
        Operation::new("EMC", vec![]),
        Operation::new("ET", vec![]),
    ]));

    let root_id = document.new_object_id();
    let heading = document.add_object(dictionary! {
        "Type" => "StructElem",
        "S" => "H1",
        "P" => root_id,
        "K" => 0,
    });
    let paragraph = document.add_object(dictionary! {
        "Type" => "StructElem",
        "S" => "P",
        "P" => root_id,
        "K" => 1,
    });
    let figure = document.add_object(dictionary! {
        "Type" => "StructElem",
        "S" => "Figure",
        "P" => root_id,
        "K" => 2,
        "Alt" => Object::string_literal("A chart"),
    });
    document.objects.insert(
        root_id,
        Object::Dictionary(dictionary! {
            "Type" => "StructElem",
            "S" => "Document",
            "K" => Object::Array(vec![
                Object::Reference(heading),
                Object::Reference(paragraph),
                Object::Reference(figure),
            ]),
        }),
    );
    let per_page = document.add_object(Object::Array(vec![
        Object::Reference(heading),
        Object::Reference(paragraph),
        Object::Reference(figure),
    ]));
    let parent_tree = document.add_object(dictionary! {
        "Nums" => vec![0.into(), Object::Reference(per_page)],
    });
    let structure_root = document.add_object(dictionary! {
        "Type" => "StructTreeRoot",
        "K" => Object::Reference(root_id),
        "ParentTree" => parent_tree,
    });

    let page_id = document.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Contents" => content_id,
        "Resources" => resources_id,
        "StructParents" => 0,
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
        "StructTreeRoot" => structure_root,
    });
    document.trailer.set("Root", catalog_id);
    document
}

fn tagged_bytes() -> Vec<u8> {
    let mut bytes = Vec::new();
    tagged_document()
        .save_to(&mut bytes)
        .expect("fixture writes");
    bytes
}

fn untagged_bytes() -> Vec<u8> {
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
    let content_id = document.add_object(page_body(vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec!["F1".into(), 12.into()]),
        Operation::new("Td", vec![72.into(), 700.into()]),
        Operation::new("Tj", vec![Object::string_literal("Plain page")]),
        Operation::new("ET", vec![]),
    ]));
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
    document.trailer.set("Root", catalog_id);
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).expect("fixture writes");
    bytes
}

/// Two paragraphs under a section, the first wrapped in two `Span`s, the second direct.
fn nested_document() -> Document {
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
    let content_id = document.add_object(page_body(vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec!["F1".into(), 12.into()]),
        Operation::new(
            "BDC",
            vec![
                "Span".into(),
                Object::Dictionary(dictionary! { "MCID" => 0 }),
            ],
        ),
        Operation::new("Td", vec![72.into(), 700.into()]),
        Operation::new("Tj", vec![Object::string_literal("Hello")]),
        Operation::new("EMC", vec![]),
        Operation::new(
            "BDC",
            vec![
                "Span".into(),
                Object::Dictionary(dictionary! { "MCID" => 1 }),
            ],
        ),
        Operation::new("Tj", vec![Object::string_literal(" world")]),
        Operation::new("EMC", vec![]),
        Operation::new(
            "BDC",
            vec!["P".into(), Object::Dictionary(dictionary! { "MCID" => 2 })],
        ),
        Operation::new("Td", vec![0.into(), (-30).into()]),
        Operation::new("Tj", vec![Object::string_literal("Second")]),
        Operation::new("EMC", vec![]),
        Operation::new("ET", vec![]),
    ]));

    let root_id = document.new_object_id();
    let section_id = document.new_object_id();
    let first_p = document.new_object_id();
    let span0 = document.add_object(dictionary! {
        "Type" => "StructElem",
        "S" => "Span",
        "P" => first_p,
        "K" => 0,
    });
    let span1 = document.add_object(dictionary! {
        "Type" => "StructElem",
        "S" => "Span",
        "P" => first_p,
        "K" => 1,
    });
    let second_p = document.add_object(dictionary! {
        "Type" => "StructElem",
        "S" => "P",
        "P" => root_id,
        "K" => 2,
    });
    document.objects.insert(
        first_p,
        Object::Dictionary(dictionary! {
            "Type" => "StructElem",
            "S" => "P",
            "P" => section_id,
            "K" => Object::Array(vec![
                Object::Reference(span0),
                Object::Reference(span1),
            ]),
        }),
    );
    document.objects.insert(
        section_id,
        Object::Dictionary(dictionary! {
            "Type" => "StructElem",
            "S" => "Sect",
            "P" => root_id,
            "K" => Object::Reference(first_p),
        }),
    );
    document.objects.insert(
        root_id,
        Object::Dictionary(dictionary! {
            "Type" => "StructElem",
            "S" => "Document",
            "K" => Object::Array(vec![
                Object::Reference(section_id),
                Object::Reference(second_p),
            ]),
        }),
    );
    let per_page = document.add_object(Object::Array(vec![
        Object::Reference(span0),
        Object::Reference(span1),
        Object::Reference(second_p),
    ]));
    let parent_tree = document.add_object(dictionary! {
        "Nums" => vec![0.into(), Object::Reference(per_page)],
    });
    let structure_root = document.add_object(dictionary! {
        "Type" => "StructTreeRoot",
        "K" => Object::Reference(root_id),
        "ParentTree" => parent_tree,
    });
    let page_id = document.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Contents" => content_id,
        "Resources" => resources_id,
        "StructParents" => 0,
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
        "StructTreeRoot" => structure_root,
    });
    document.trailer.set("Root", catalog_id);
    document
}

#[test]
fn a_tagged_pdf_reads_its_tree_roles_alt_previews_and_reading_order() {
    let tree = read_tree(&tagged_bytes()).expect("the tagged fixture parses");
    assert!(tree.has_tree, "a document with a StructTreeRoot has a tree");
    let root = tree.root.expect("the tree has a root");
    assert_eq!(root.role, "Document");
    let roles: Vec<&str> = root
        .children
        .iter()
        .map(|node| node.role.as_str())
        .collect();
    assert_eq!(roles, ["H1", "P", "Figure"]);

    let heading = &root.children[0];
    let paragraph = &root.children[1];
    let figure = &root.children[2];
    assert_eq!(heading.preview, "Title");
    assert_eq!(paragraph.preview, "Body text");
    assert_eq!(figure.preview, "A chart");
    assert_eq!(figure.alt.as_deref(), Some("A chart"));
    assert_eq!(heading.alt, None);

    assert_eq!(heading.reading_position, Some(1));
    assert_eq!(paragraph.reading_position, Some(2));
    assert_eq!(
        figure.reading_position, None,
        "a figure is not a text-bearing leaf node"
    );

    assert_eq!(heading.content, vec![NodeContent { page: 0, mcid: 0 }]);
    assert_eq!(paragraph.content, vec![NodeContent { page: 0, mcid: 1 }]);
    assert_eq!(figure.content, vec![NodeContent { page: 0, mcid: 2 }]);
    assert_eq!(
        root.content,
        vec![
            NodeContent { page: 0, mcid: 0 },
            NodeContent { page: 0, mcid: 1 },
            NodeContent { page: 0, mcid: 2 },
        ],
        "a container carries the content of its whole subtree"
    );
}

#[test]
fn an_untagged_pdf_reports_no_tree() {
    let tree = read_tree(&untagged_bytes()).expect("the untagged fixture parses");
    assert!(!tree.has_tree);
    assert!(tree.root.is_none());
}

#[test]
fn a_nested_subtree_aggregates_content_and_numbers_leaves_depth_first() {
    let mut bytes = Vec::new();
    nested_document()
        .save_to(&mut bytes)
        .expect("fixture writes");
    let tree = read_tree(&bytes).expect("the nested fixture parses");
    let root = tree.root.expect("root");
    assert_eq!(root.role, "Document");

    let section = &root.children[0];
    assert_eq!(section.role, "Sect");
    assert_eq!(
        section.preview, "Hello",
        "preview bubbles up from the child"
    );
    assert_eq!(
        section.content,
        vec![
            NodeContent { page: 0, mcid: 0 },
            NodeContent { page: 0, mcid: 1 },
        ]
    );

    let first_p = &section.children[0];
    assert_eq!(first_p.role, "P");
    assert_eq!(first_p.preview, "Hello");
    assert_eq!(
        first_p.reading_position, None,
        "a paragraph with child spans is not a leaf"
    );
    assert_eq!(first_p.children.len(), 2);
    assert_eq!(first_p.children[0].reading_position, Some(1));
    assert_eq!(first_p.children[1].reading_position, Some(2));

    let second_p = &root.children[1];
    assert_eq!(second_p.role, "P");
    assert_eq!(second_p.preview, "Second");
    assert_eq!(second_p.reading_position, Some(3));
}

#[test]
fn a_figure_without_alt_or_text_shows_the_no_text_placeholder() {
    let mut document = tagged_document();
    // Strip the figure's /Alt and the page's /StructParents so its MCID resolves to nothing:
    // a figure with no alternate text and no text of its own.
    for (_, object) in document.objects.iter_mut() {
        if let Object::Dictionary(dict) = object {
            let is_figure = dict
                .get(b"S")
                .ok()
                .and_then(|role| role.as_name().ok())
                .is_some_and(|name| name == b"Figure");
            if is_figure {
                dict.remove(b"Alt");
            }
            let is_page = dict
                .get(b"Type")
                .ok()
                .and_then(|kind| kind.as_name().ok())
                .is_some_and(|name| name == b"Page");
            if is_page {
                dict.remove(b"StructParents");
            }
        }
    }
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).expect("fixture writes");
    let tree = read_tree(&bytes).expect("the fixture parses");
    let root = tree.root.expect("root");
    let figure = &root.children[2];
    assert_eq!(figure.role, "Figure");
    assert_eq!(figure.alt, None);
    assert_eq!(figure.preview, "(no text)");
}

/// An untagged page with a heading, two body lines, a second paragraph, two list items, an
/// image and a Form XObject that carries text autotag does not own.
fn autotag_document() -> Document {
    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();
    let font_id = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    });
    let image_id = document.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => 8,
            "Height" => 8,
            "ColorSpace" => "DeviceGray",
            "BitsPerComponent" => 8,
        },
        vec![0u8; 64],
    ));
    let form_id = document.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        },
        page_body(vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 12.into()]),
            Operation::new("Td", vec![72.into(), 300.into()]),
            Operation::new("Tj", vec![Object::string_literal("Inside form")]),
            Operation::new("ET", vec![]),
        ])
        .content,
    ));
    let resources_id = document.add_object(dictionary! {
        "Font" => dictionary! { "F1" => font_id },
        "XObject" => dictionary! { "Im1" => image_id, "Fm1" => form_id },
    });
    let content_id = document.add_object(page_body(vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec!["F1".into(), 24.into()]),
        Operation::new(
            "Tm",
            vec![
                1.into(),
                0.into(),
                0.into(),
                1.into(),
                72.into(),
                700.into(),
            ],
        ),
        Operation::new("Tj", vec![Object::string_literal("Heading")]),
        Operation::new("Tf", vec!["F1".into(), 12.into()]),
        Operation::new(
            "Tm",
            vec![
                1.into(),
                0.into(),
                0.into(),
                1.into(),
                72.into(),
                660.into(),
            ],
        ),
        Operation::new("Tj", vec![Object::string_literal("First line")]),
        Operation::new(
            "Tm",
            vec![
                1.into(),
                0.into(),
                0.into(),
                1.into(),
                72.into(),
                646.into(),
            ],
        ),
        Operation::new("Tj", vec![Object::string_literal("second line")]),
        Operation::new(
            "Tm",
            vec![
                1.into(),
                0.into(),
                0.into(),
                1.into(),
                72.into(),
                610.into(),
            ],
        ),
        Operation::new("Tj", vec![Object::string_literal("Another paragraph")]),
        Operation::new(
            "Tm",
            vec![
                1.into(),
                0.into(),
                0.into(),
                1.into(),
                72.into(),
                570.into(),
            ],
        ),
        Operation::new("Tj", vec![Object::string_literal("- One")]),
        Operation::new(
            "Tm",
            vec![
                1.into(),
                0.into(),
                0.into(),
                1.into(),
                72.into(),
                552.into(),
            ],
        ),
        Operation::new("Tj", vec![Object::string_literal("- Two")]),
        Operation::new("ET", vec![]),
        Operation::new("q", vec![]),
        Operation::new(
            "cm",
            vec![
                200.into(),
                0.into(),
                0.into(),
                100.into(),
                72.into(),
                400.into(),
            ],
        ),
        Operation::new("Do", vec!["Im1".into()]),
        Operation::new("Q", vec![]),
        Operation::new("q", vec![]),
        Operation::new("Do", vec!["Fm1".into()]),
        Operation::new("Q", vec![]),
    ]));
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
    document.trailer.set("Root", catalog_id);
    document
}

fn autotag_bytes() -> Vec<u8> {
    let mut bytes = Vec::new();
    autotag_document()
        .save_to(&mut bytes)
        .expect("fixture writes");
    bytes
}

fn scratch_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dr-a11y-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

#[test]
fn moving_a_paragraph_up_swaps_it_with_the_preceding_sibling_in_the_new_copy() {
    let source = tagged_bytes();
    let tree = read_tree(&source).expect("fixture parses");
    let paragraph_id = tree.root.as_ref().unwrap().children[1].id;

    let moved = move_node_in_bytes(&source, paragraph_id, MoveDirection::Up)
        .expect("the paragraph can move up");
    let after = read_tree(&moved).expect("the written bytes parse");
    let root = after.root.expect("root");
    let roles: Vec<&str> = root
        .children
        .iter()
        .map(|node| node.role.as_str())
        .collect();
    assert_eq!(
        roles,
        ["P", "H1", "Figure"],
        "the paragraph swapped with the heading"
    );
    assert_eq!(root.children[0].reading_position, Some(1));
    assert_eq!(root.children[1].reading_position, Some(2));
    assert_eq!(
        root.children[2].reading_position, None,
        "the figure is still not a text-bearing leaf"
    );
    assert_eq!(
        read_tree(&source).unwrap().root.unwrap().children[0].role,
        "H1",
        "the source bytes are untouched"
    );
}

#[test]
fn moving_a_section_moves_its_whole_subtree_as_one_unit() {
    let mut source = Vec::new();
    nested_document()
        .save_to(&mut source)
        .expect("fixture writes");
    let tree = read_tree(&source).expect("fixture parses");
    let root = tree.root.as_ref().unwrap();
    let section_id = root.children[0].id;

    let moved = move_node_in_bytes(&source, section_id, MoveDirection::Down)
        .expect("the section can move down");
    let after = read_tree(&moved).expect("written bytes parse");
    let root = after.root.expect("root");
    let roles: Vec<&str> = root
        .children
        .iter()
        .map(|node| node.role.as_str())
        .collect();
    assert_eq!(
        roles,
        ["P", "Sect"],
        "the section moved past the second paragraph"
    );
    assert_eq!(root.children[0].reading_position, Some(1));
    let section = &root.children[1];
    assert_eq!(section.role, "Sect");
    assert_eq!(
        section.children.len(),
        1,
        "the section's subtree moved with it"
    );
    let inner_p = &section.children[0];
    assert_eq!(inner_p.reading_position, None);
    assert_eq!(inner_p.children[0].reading_position, Some(2));
    assert_eq!(inner_p.children[1].reading_position, Some(3));
}

#[test]
fn an_untagged_document_refuses_to_reorder() {
    let error = move_node_in_bytes(&untagged_bytes(), 0, MoveDirection::Up)
        .expect_err("no tree, no reorder");
    assert!(
        error.to_string().contains("no tag tree"),
        "the refusal names the missing tree: {error}"
    );
}

#[test]
fn the_first_node_cannot_move_up_and_the_last_cannot_move_down() {
    let source = tagged_bytes();
    let tree = read_tree(&source).expect("fixture parses");
    let root = tree.root.as_ref().unwrap();
    let heading_id = root.children[0].id;
    let figure_id = root.children[2].id;
    let up = move_node_in_bytes(&source, heading_id, MoveDirection::Up)
        .expect_err("the heading is already first");
    assert!(up.to_string().contains("already first"), "{up}");
    let down = move_node_in_bytes(&source, figure_id, MoveDirection::Down)
        .expect_err("the figure is already last");
    assert!(down.to_string().contains("already last"), "{down}");
}

#[test]
fn reordering_writes_a_new_sibling_copy_and_leaves_the_source_untouched() {
    let dir = scratch_dir("reorder");
    let source_path = dir.join("tagged.pdf");
    let source = tagged_bytes();
    std::fs::write(&source_path, &source).expect("fixture writes");
    let tree = read_tree(&source).expect("fixture parses");
    let paragraph_id = tree.root.as_ref().unwrap().children[1].id;

    let target = dir.join("tagged (edited).pdf");
    let outcome = reorder_to(
        &source_path,
        &target,
        paragraph_id,
        MoveDirection::Up,
        |candidate| candidate.exists(),
    )
    .expect("the reorder writes a copy");

    assert_eq!(outcome.path, target.to_string_lossy());
    assert!(target.exists(), "the copy landed beside the source");
    assert_eq!(
        std::fs::read(&source_path).expect("source still readable"),
        source,
        "the original document is untouched"
    );
    let root = outcome.tree.root.expect("root");
    let roles: Vec<&str> = root
        .children
        .iter()
        .map(|node| node.role.as_str())
        .collect();
    assert_eq!(
        roles,
        ["P", "H1", "Figure"],
        "the returned tree reads the written bytes"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn autotag_tags_headings_paragraphs_lists_and_figures_with_an_honest_left_summary() {
    let bytes = autotag_bytes();
    let (written, summary) = autotag_in_bytes(&bytes).expect("autotag writes a tree");
    let tree = read_tree(&written).expect("the written bytes parse");
    assert!(tree.has_tree, "autotag writes a StructTreeRoot");
    let root = tree.root.expect("root");
    assert_eq!(root.role, "Document");
    let roles: Vec<&str> = root
        .children
        .iter()
        .map(|node| node.role.as_str())
        .collect();
    assert_eq!(roles, ["H1", "P", "P", "L", "Figure"]);

    let heading = &root.children[0];
    assert_eq!(heading.preview, "Heading");
    assert_eq!(heading.reading_position, Some(1));

    let first_p = &root.children[1];
    assert_eq!(first_p.preview, "First line");
    assert_eq!(first_p.reading_position, Some(2));
    assert_eq!(
        first_p.content.len(),
        2,
        "two lines merged into one paragraph"
    );

    let second_p = &root.children[2];
    assert_eq!(second_p.preview, "Another paragraph");
    assert_eq!(second_p.reading_position, Some(3));

    let list = &root.children[3];
    assert_eq!(list.children.len(), 2, "two list items");
    assert_eq!(list.children[0].role, "LI");
    let lbody = &list.children[0].children[0];
    assert_eq!(lbody.role, "LBody");
    let item_p = &lbody.children[0];
    assert_eq!(item_p.role, "P");
    assert_eq!(item_p.reading_position, Some(4));
    assert_eq!(
        list.children[1].children[0].children[0].reading_position,
        Some(5)
    );

    let figure = &root.children[4];
    assert_eq!(figure.role, "Figure");
    assert_eq!(figure.reading_position, None);
    assert_eq!(figure.alt, None);

    assert_eq!(summary.headings, 1);
    assert_eq!(summary.paragraphs, 2);
    assert_eq!(summary.list_items, 2);
    assert_eq!(summary.figures, 1);
    assert!(
        summary
            .left_untagged
            .iter()
            .any(|line| line.contains("no alternate text")),
        "the summary reports the figure needs /Alt: {:?}",
        summary.left_untagged
    );
    assert!(
        summary
            .left_untagged
            .iter()
            .any(|line| line.contains("Form XObjects")),
        "the summary reports the form text it left untagged: {:?}",
        summary.left_untagged
    );
}

#[test]
fn autotag_writes_a_new_sibling_copy_and_leaves_the_source_untouched() {
    let dir = scratch_dir("autotag");
    let source_path = dir.join("untagged.pdf");
    let source = autotag_bytes();
    std::fs::write(&source_path, &source).expect("fixture writes");
    let target = dir.join("untagged (edited).pdf");

    let outcome =
        autotag_to(&source_path, &target, |candidate| candidate.exists()).expect("autotag copy");

    assert_eq!(outcome.path, target.to_string_lossy());
    assert!(target.exists(), "the copy landed beside the source");
    assert_eq!(
        std::fs::read(&source_path).expect("source still readable"),
        source,
        "the original document is untouched"
    );
    assert!(outcome.tree.has_tree);
    assert_eq!(outcome.summary.headings, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_already_tagged_document_refuses_autotag() {
    let error = autotag_in_bytes(&tagged_bytes()).expect_err("an existing tree is not overwritten");
    assert!(
        error.to_string().contains("already has a tag tree"),
        "the refusal names the existing tree: {error}"
    );
}

#[test]
fn a_page_with_nothing_to_tag_refuses_autotag() {
    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();
    let resources_id = document.add_object(dictionary! {});
    let content_id = document.add_object(page_body(vec![
        Operation::new("q", vec![]),
        Operation::new("Q", vec![]),
    ]));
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
    document.trailer.set("Root", catalog_id);
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).expect("fixture writes");

    let error = autotag_in_bytes(&bytes).expect_err("nothing to tag");
    assert!(
        error.to_string().contains("no text or images"),
        "the refusal says why it wrote nothing: {error}"
    );
}
