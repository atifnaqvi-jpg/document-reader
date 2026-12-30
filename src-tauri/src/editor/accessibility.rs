//! P3.15 — the accessibility suite's read side: the document's tag tree.
//!
//! A tagged PDF carries its logical structure in `/StructTreeRoot`: a tree of `/StructElem`
//! nodes (Document, Sect, H1, P, Span, Figure, …) whose `/K` kids name the marked-content
//! units (`MCID`) on each page, resolved through the page's `/StructParents` and the root's
//! `/ParentTree`. This module reads that tree for the Accessibility panel: role, alternate
//! text, a text preview, the page/MCID content each node owns, and the reading-order position
//! of each leaf text-bearing node (the tree's `/K` order, depth-first).
//!
//! Nothing here writes and nothing invents structure: a document without a `/StructTreeRoot`
//! reports `has_tree: false` rather than a synthetic tree.

use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::HashMap;

use crate::model::AppError;

/// The document's tag tree, as the Accessibility panel shows it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessibilityTree {
    /// False when the document has no usable `/StructTreeRoot` (an untagged PDF).
    pub has_tree: bool,
    /// The root element (normally `/Document`), when a tree exists.
    pub root: Option<TagNode>,
}

/// One structure element in the tag tree.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagNode {
    /// Stable id within this tree, for selection and React keys.
    pub id: usize,
    /// The structure role (`/S`, after `/RoleMap`), e.g. `Document`, `H1`, `P`, `Figure`.
    pub role: String,
    /// The element's `/Alt` alternate text, when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
    /// The element's `/ActualText`, when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual_text: Option<String>,
    /// The `/Alt` if set, else the first text of the node's content, else `(no text)`.
    pub preview: String,
    /// 1-based reading-order position for a leaf text-bearing node (`Span`/`P`/`H` level),
    /// assigned in the tree's `/K` order (depth-first, first child first).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reading_position: Option<usize>,
    /// The content this node owns, including its subtree's, in page/MCID order.
    pub content: Vec<NodeContent>,
    /// Child structure elements, in `/K` order.
    pub children: Vec<TagNode>,
}

/// One marked-content unit a structure node points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeContent {
    /// 0-based page index.
    pub page: u32,
    /// The page's MCID.
    pub mcid: i64,
}

/// Roles that carry words at the leaf level (P3.15 ruling 2026-12-29: `Span`/`P`/`H`, not
/// the `Document`-level containers).
fn is_text_leaf_role(role: &str) -> bool {
    matches!(
        role,
        "Span" | "P" | "H" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6"
    )
}

/// Reads the tag tree from PDF bytes.
pub fn read_tree(bytes: &[u8]) -> Result<AccessibilityTree, AppError> {
    let document = Document::load_mem(bytes)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
    Ok(tree_of(&document))
}

/// Reads the tag tree from an already-loaded document.
pub fn tree_of(document: &Document) -> AccessibilityTree {
    let Some(root_dict) = structure_root(document) else {
        return AccessibilityTree {
            has_tree: false,
            root: None,
        };
    };
    let children = Builder::new(document, &root_dict).build_root(&root_dict);
    let Some(root) = children else {
        return AccessibilityTree {
            has_tree: false,
            root: None,
        };
    };
    let mut root = root;
    let mut next = 0usize;
    assign_reading_positions(std::slice::from_mut(&mut root), &mut next);
    AccessibilityTree {
        has_tree: true,
        root: Some(root),
    }
}

fn structure_root(document: &Document) -> Option<Dictionary> {
    let catalog = document.catalog().ok()?;
    let root = catalog.get(b"StructTreeRoot").ok()?;
    let (_, resolved) = document.dereference(root).ok()?;
    resolved.as_dict().ok().cloned()
}

fn element_dict(document: &Document, id: ObjectId) -> Option<&Dictionary> {
    document
        .get_object(id)
        .ok()
        .and_then(|object| object.as_dict().ok())
}

/// A `/K` entry that is a structure element, not a direct MCID or a marked-content/object ref.
enum Kid {
    Ref(ObjectId),
    Inline(Dictionary),
}

fn is_content_reference(dict: &Dictionary) -> bool {
    if let Ok(kind) = dict.get(b"Type").and_then(|object| object.as_name()) {
        if kind == b"MCR" || kind == b"OBJR" {
            return true;
        }
    }
    dict.get(b"MCID").is_ok() && dict.get(b"S").is_err()
}

fn push_unique(content: &mut Vec<NodeContent>, item: NodeContent) {
    if !content.contains(&item) {
        content.push(item);
    }
}

struct Builder<'a> {
    document: &'a Document,
    role_map: Dictionary,
    content: HashMap<ObjectId, Vec<NodeContent>>,
    texts: HashMap<(u32, i64), String>,
    next_id: usize,
    stack: Vec<ObjectId>,
}

impl<'a> Builder<'a> {
    fn new(document: &'a Document, root: &Dictionary) -> Self {
        let role_map = root
            .get(b"RoleMap")
            .ok()
            .and_then(|object| document.dereference(object).ok())
            .and_then(|(_, resolved)| resolved.as_dict().ok().cloned())
            .unwrap_or_default();
        Self {
            document,
            role_map,
            content: page_content_map(document, root),
            texts: page_texts(document),
            next_id: 0,
            stack: Vec::new(),
        }
    }

    fn build_root(&mut self, root: &Dictionary) -> Option<TagNode> {
        let kids = self.kid_elements(root);
        if kids.is_empty() {
            return None;
        }
        if kids.len() == 1 {
            return Some(self.build_kid(&kids[0]));
        }
        let id = self.next_id;
        self.next_id += 1;
        let children: Vec<TagNode> = kids.iter().map(|kid| self.build_kid(kid)).collect();
        let mut content = Vec::new();
        for child in &children {
            for item in &child.content {
                push_unique(&mut content, *item);
            }
        }
        let preview = first_text(&content, &self.texts).unwrap_or_else(|| "(no text)".to_string());
        Some(TagNode {
            id,
            role: "StructTreeRoot".to_string(),
            alt: None,
            actual_text: None,
            preview,
            reading_position: None,
            content,
            children,
        })
    }

    fn build_kid(&mut self, kid: &Kid) -> TagNode {
        match kid {
            Kid::Ref(id) => {
                let dict = element_dict(self.document, *id)
                    .cloned()
                    .unwrap_or_default();
                self.build_node(Some(*id), &dict)
            }
            Kid::Inline(dict) => self.build_node(None, dict),
        }
    }

    fn build_node(&mut self, element_id: Option<ObjectId>, dict: &Dictionary) -> TagNode {
        let id = self.next_id;
        self.next_id += 1;
        let role = self.role_for(dict);
        let alt = dict.get(b"Alt").ok().and_then(string_object);
        let actual_text = dict.get(b"ActualText").ok().and_then(string_object);
        let mut content = element_id
            .and_then(|element_id| self.content.get(&element_id).cloned())
            .unwrap_or_default();

        if element_id.is_some_and(|element_id| self.stack.contains(&element_id)) {
            return TagNode {
                id,
                role,
                preview: alt.clone().unwrap_or_else(|| "(no text)".to_string()),
                alt,
                actual_text,
                reading_position: None,
                content,
                children: Vec::new(),
            };
        }
        if let Some(element_id) = element_id {
            self.stack.push(element_id);
        }

        let kids = self.kid_elements(dict);
        let children: Vec<TagNode> = kids.iter().map(|kid| self.build_kid(kid)).collect();
        if element_id.is_some() {
            self.stack.pop();
        }

        for child in &children {
            for item in &child.content {
                push_unique(&mut content, *item);
            }
        }
        let preview = if let Some(alt) = &alt {
            alt.clone()
        } else {
            first_text(&content, &self.texts).unwrap_or_else(|| "(no text)".to_string())
        };
        TagNode {
            id,
            role,
            alt,
            actual_text,
            preview,
            reading_position: None,
            content,
            children,
        }
    }

    fn role_for(&self, dict: &Dictionary) -> String {
        let raw = dict
            .get(b"S")
            .ok()
            .and_then(|object| object.as_name().ok())
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .unwrap_or_else(|| "Unknown".to_string());
        let mut current = raw;
        for _ in 0..16 {
            let Some(next) = self
                .role_map
                .get(current.as_bytes())
                .ok()
                .and_then(|object| object.as_name().ok())
                .map(|name| String::from_utf8_lossy(name).into_owned())
            else {
                break;
            };
            if next == current {
                break;
            }
            current = next;
        }
        current
    }

    fn kid_elements(&self, dict: &Dictionary) -> Vec<Kid> {
        let mut kids = Vec::new();
        if let Ok(k_value) = dict.get(b"K") {
            self.collect_kid(k_value, &mut kids);
        }
        kids
    }

    fn collect_kid(&self, object: &Object, out: &mut Vec<Kid>) {
        match object {
            Object::Reference(id) => {
                let Ok((_, resolved)) = self.document.dereference(object) else {
                    return;
                };
                match resolved {
                    Object::Array(items) => {
                        for item in items {
                            self.collect_kid(item, out);
                        }
                    }
                    Object::Dictionary(dict) => {
                        if !is_content_reference(dict) {
                            out.push(Kid::Ref(*id));
                        }
                    }
                    _ => {}
                }
            }
            Object::Dictionary(dict) => {
                if !is_content_reference(dict) {
                    out.push(Kid::Inline(dict.clone()));
                }
            }
            Object::Array(items) => {
                for item in items {
                    self.collect_kid(item, out);
                }
            }
            _ => {}
        }
    }
}

fn string_object(object: &Object) -> Option<String> {
    match object {
        Object::String(bytes, _) => Some(crate::editor::forms::decode_text_string(bytes)),
        _ => None,
    }
}

/// Maps each structure element to the page/MCID units that point at it, via every page's
/// `/StructParents` and the root's `/ParentTree`.
fn page_content_map(document: &Document, root: &Dictionary) -> HashMap<ObjectId, Vec<NodeContent>> {
    let mut map: HashMap<ObjectId, Vec<NodeContent>> = HashMap::new();
    let Some(parent_tree) = root.get(b"ParentTree").ok() else {
        return map;
    };
    for (&page_number, &page_id) in document.get_pages().iter() {
        let Some(page) = element_dict(document, page_id) else {
            continue;
        };
        let Some(struct_parents) = page
            .get(b"StructParents")
            .ok()
            .and_then(|object| object.as_i64().ok())
        else {
            continue;
        };
        let Some(entry) =
            crate::editor::textlocate::number_tree_lookup(document, parent_tree, struct_parents)
        else {
            continue;
        };
        let entry = document
            .dereference(&entry)
            .ok()
            .map(|(_, resolved)| resolved.clone())
            .unwrap_or(entry);
        let items = match entry {
            Object::Array(items) => items,
            other => vec![other],
        };
        for (mcid, item) in items.iter().enumerate() {
            let Some(element_id) = crate::editor::textlocate::referenced_element(document, item)
            else {
                continue;
            };
            map.entry(element_id).or_default().push(NodeContent {
                page: page_number - 1,
                mcid: mcid as i64,
            });
        }
    }
    map
}

/// The decoded text under each page MCID, so a node's preview can name its words.
fn page_texts(document: &Document) -> HashMap<(u32, i64), String> {
    let mut texts: HashMap<(u32, i64), String> = HashMap::new();
    for (&page_number, &page_id) in document.get_pages().iter() {
        let Ok(runs) = crate::editor::textlocate::locate_runs(document, page_id) else {
            continue;
        };
        for run in runs {
            for marked in &run.marked_content {
                if let Some(mcid) = marked.mcid {
                    texts
                        .entry((page_number - 1, mcid))
                        .or_default()
                        .push_str(&run.text);
                }
            }
        }
    }
    texts
}

fn first_text(content: &[NodeContent], texts: &HashMap<(u32, i64), String>) -> Option<String> {
    for item in content {
        if let Some(text) = texts.get(&(item.page, item.mcid)) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn assign_reading_positions(nodes: &mut [TagNode], next: &mut usize) {
    for node in nodes {
        let is_leaf_text =
            node.children.is_empty() && is_text_leaf_role(&node.role) && !node.content.is_empty();
        if is_leaf_text {
            *next += 1;
            node.reading_position = Some(*next);
        } else {
            assign_reading_positions(&mut node.children, next);
        }
    }
}
