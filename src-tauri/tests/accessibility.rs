//! P3.15.1 — the tags tree.
//!
//! Reads a document's `/StructTreeRoot` as the accessibility panel shows it: the tree of
//! structure elements with each node's role, alternate text and a text preview, the content
//! (page + MCID) a node owns, and the reading-order position of each leaf text-bearing node.
//! A document with no structure tree says so rather than inventing one.

use document_reader_lib::editor::accessibility::{read_tree, NodeContent};
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};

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
