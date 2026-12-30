//! P3.15 — the accessibility suite's read side: the document's tag tree.
//!
//! A tagged PDF carries its logical structure in `/StructTreeRoot`: a tree of `/StructElem`
//! nodes (Document, Sect, H1, P, Span, Figure, …) whose `/K` kids name the marked-content
//! units (`MCID`) on each page, resolved through the page's `/StructParents` and the root's
//! `/ParentTree`. This module reads that tree for the Accessibility panel: role, alternate
//! text, a text preview, the page/MCID content each node owns, and the reading-order position
//! of each leaf text-bearing node (the tree's `/K` order, depth-first).
//!
//! The read side invents nothing: a document without a `/StructTreeRoot` reports `has_tree:
//! false` rather than a synthetic tree. The write side (P3.15.2) moves one structure element in
//! its parent's `/K` (a subtree moves as one unit), and writes the result to a new sibling copy.

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::HashMap;
use std::path::Path;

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

/// Which way a reading-order move goes (P3.15.2, design D5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MoveDirection {
    Up,
    Down,
}

/// The outcome of a reading-order move: where the copy was written, and the tree as the
/// written bytes read back.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReorderOutcome {
    pub path: String,
    pub tree: AccessibilityTree,
}

/// What autotag tagged, and what it honestly left untagged (P3.15.3, design D6).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutotagSummary {
    pub headings: usize,
    pub paragraphs: usize,
    pub list_items: usize,
    pub figures: usize,
    pub left_untagged: Vec<String>,
}

/// The outcome of autotag: where the new copy was written, the tree re-read from it, and the
/// summary of what was tagged and left untagged.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutotagOutcome {
    pub path: String,
    pub tree: AccessibilityTree,
    pub summary: AutotagSummary,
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
    tree_with_objects(document).0
}

/// The tree plus the structure-element object id behind each node id (P3.15.2 needs the id to
/// move a node in its parent's `/K`; the synthetic `StructTreeRoot` root and inline dictionaries
/// have none).
fn tree_with_objects(document: &Document) -> (AccessibilityTree, Vec<Option<ObjectId>>) {
    let Some(root_dict) = structure_root(document) else {
        return (
            AccessibilityTree {
                has_tree: false,
                root: None,
            },
            Vec::new(),
        );
    };
    let mut builder = Builder::new(document, &root_dict);
    let built = builder.build_root(&root_dict);
    let objects = builder.objects;
    let Some(mut root) = built else {
        return (
            AccessibilityTree {
                has_tree: false,
                root: None,
            },
            objects,
        );
    };
    let mut next = 0usize;
    assign_reading_positions(std::slice::from_mut(&mut root), &mut next);
    (
        AccessibilityTree {
            has_tree: true,
            root: Some(root),
        },
        objects,
    )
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
    /// Node id → the structure-element object id behind it (None for a synthetic root or an
    /// inline dictionary kid).
    objects: Vec<Option<ObjectId>>,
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
            objects: Vec::new(),
            stack: Vec::new(),
        }
    }

    fn allocate(&mut self, element: Option<ObjectId>) -> usize {
        let id = self.objects.len();
        self.objects.push(element);
        id
    }

    fn build_root(&mut self, root: &Dictionary) -> Option<TagNode> {
        let kids = self.kid_elements(root);
        if kids.is_empty() {
            return None;
        }
        if kids.len() == 1 {
            return Some(self.build_kid(&kids[0]));
        }
        let id = self.allocate(None);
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
        let id = self.allocate(element_id);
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

/// Where the parent's `/K` array lives, so the swap can mutate it in place.
enum KStorage {
    /// Inline in the parent dictionary at this object id.
    InDictionary(ObjectId),
    /// An indirect array object at this object id.
    InObject(ObjectId),
}

/// A whole-tree description in tree order, so the write can prove the move changed the order.
fn order_signature(
    tree: &AccessibilityTree,
) -> Vec<(String, String, Vec<NodeContent>, Option<usize>)> {
    fn walk(node: &TagNode, out: &mut Vec<(String, String, Vec<NodeContent>, Option<usize>)>) {
        out.push((
            node.role.clone(),
            node.preview.clone(),
            node.content.clone(),
            node.reading_position,
        ));
        for child in &node.children {
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    if let Some(root) = &tree.root {
        walk(root, &mut out);
    }
    out
}

/// A `/K` entry that is another structure element (not an MCID integer and not a content
/// reference), which is what a move swaps with.
fn is_element_kid(document: &Document, object: &Object) -> bool {
    match object {
        Object::Reference(id) => element_dict(document, *id)
            .is_some_and(|dict| !is_content_reference(dict) && dict.get(b"S").is_ok()),
        Object::Dictionary(dict) => !is_content_reference(dict) && dict.get(b"S").is_ok(),
        _ => false,
    }
}

/// Moves one structure element up or down among its siblings in its parent's `/K` (P3.15.2).
///
/// The unit that moves is the element's reference in the parent's kid array, so a subtree (an
/// `L` with its `LI`s, a `Sect`) moves as one unit. Only element kids are crossed: direct MCID
/// integers and content references keep their place in the array.
fn move_node(
    document: &mut Document,
    node_id: usize,
    direction: MoveDirection,
) -> Result<(), AppError> {
    let (tree, objects) = tree_with_objects(document);
    if !tree.has_tree {
        return Err(AppError::Other(
            "this document has no tag tree to reorder".to_string(),
        ));
    }
    let element_id = *objects
        .get(node_id)
        .and_then(|object| object.as_ref())
        .ok_or_else(|| {
            AppError::Other(format!(
                "node {node_id} is not a structure element that can be moved"
            ))
        })?;

    let parent_id = {
        let element = element_dict(document, element_id).ok_or_else(|| {
            AppError::Other("the structure element is missing from the document".to_string())
        })?;
        match element.get(b"P").ok() {
            Some(Object::Reference(id)) => *id,
            Some(Object::Dictionary(_)) => {
                return Err(AppError::Other(
                    "the node's parent is an inline dictionary and cannot be reordered".to_string(),
                ))
            }
            _ => {
                return Err(AppError::Other(
                    "the root structure element has no parent to reorder within".to_string(),
                ))
            }
        }
    };

    let (storage, index, other) = {
        let parent = element_dict(document, parent_id)
            .ok_or_else(|| AppError::Other("the node's parent is not a dictionary".to_string()))?;
        let (storage, items) = match parent.get(b"K").ok() {
            Some(Object::Array(items)) => (KStorage::InDictionary(parent_id), items.as_slice()),
            Some(Object::Reference(array_id)) => {
                let resolved = document
                    .get_object(*array_id)
                    .ok()
                    .and_then(|o| o.as_array().ok());
                let Some(items) = resolved else {
                    return Err(AppError::Other(
                        "the node has no siblings to swap with".to_string(),
                    ));
                };
                (KStorage::InObject(*array_id), items.as_slice())
            }
            _ => {
                return Err(AppError::Other(
                    "the node has no siblings to swap with".to_string(),
                ))
            }
        };
        let index = items
            .iter()
            .position(|entry| matches!(entry, Object::Reference(id) if *id == element_id))
            .ok_or_else(|| {
                AppError::Other("the node is not in its parent's kid array".to_string())
            })?;
        let other = match direction {
            MoveDirection::Up => (0..index)
                .rev()
                .find(|&i| is_element_kid(document, &items[i])),
            MoveDirection::Down => {
                ((index + 1)..items.len()).find(|&i| is_element_kid(document, &items[i]))
            }
        }
        .ok_or_else(|| {
            AppError::Other(match direction {
                MoveDirection::Up => "the node is already first in reading order".to_string(),
                MoveDirection::Down => "the node is already last in reading order".to_string(),
            })
        })?;
        (storage, index, other)
    };

    let items = match storage {
        KStorage::InDictionary(id) => {
            let dict = document
                .get_object_mut(id)
                .and_then(Object::as_dict_mut)
                .map_err(|_| AppError::Other("the parent is not a dictionary".to_string()))?;
            dict.get_mut(b"K")
                .and_then(Object::as_array_mut)
                .map_err(|_| AppError::Other("the parent's /K is not an array".to_string()))?
        }
        KStorage::InObject(id) => document
            .get_object_mut(id)
            .and_then(Object::as_array_mut)
            .map_err(|_| AppError::Other("the parent's /K is not an array".to_string()))?,
    };
    items.swap(index, other);
    Ok(())
}

/// Moves one structure element in the decoded PDF bytes and returns the new bytes.
pub fn move_node_in_bytes(
    bytes: &[u8],
    node_id: usize,
    direction: MoveDirection,
) -> Result<Vec<u8>, AppError> {
    let mut document = Document::load_mem(bytes)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
    let before = order_signature(&tree_of(&document));
    move_node(&mut document, node_id, direction)?;
    document.renumber_objects();
    document.compress();
    let mut out = Vec::new();
    document
        .save_to(&mut out)
        .map_err(|error| AppError::Other(format!("could not write PDF: {error}")))?;
    let reloaded = Document::load_mem(&out)
        .map_err(|error| AppError::Other(format!("could not read the written PDF: {error}")))?;
    let after = order_signature(&tree_of(&reloaded));
    if after == before {
        return Err(AppError::Other(
            "the move did not change the reading order".to_string(),
        ));
    }
    Ok(out)
}

/// Moves one structure element and writes the result to a new sibling copy (P3.15.2, design D10).
///
/// The tree returned is read from the written bytes, not echoed from the request.
pub fn reorder_to<F>(
    source: &Path,
    target: &Path,
    node_id: usize,
    direction: MoveDirection,
    exists: F,
) -> Result<ReorderOutcome, AppError>
where
    F: Fn(&Path) -> bool,
{
    let source_bytes = std::fs::read(source)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
    let bytes = move_node_in_bytes(&source_bytes, node_id, direction)?;
    let final_path = if exists(target) {
        crate::editor::save::next_edited_path(target, exists)?
    } else {
        target.to_path_buf()
    };
    crate::editor::save::write_atomically(&final_path, &bytes)?;
    let written = std::fs::read(&final_path).map_err(|error| {
        AppError::Other(format!("could not read {}: {error}", final_path.display()))
    })?;
    Ok(ReorderOutcome {
        path: final_path.to_string_lossy().to_string(),
        tree: read_tree(&written)?,
    })
}

#[derive(Default)]
struct AutotagCounts {
    headings: usize,
    paragraphs: usize,
    list_items: usize,
    figures: usize,
}

struct PlannedNode {
    role: String,
    /// Page-level content operations this node wraps (text-showing ops or image `Do` ops).
    ops: Vec<usize>,
    children: Vec<PlannedNode>,
    id: Option<ObjectId>,
    mcids: Vec<i64>,
}

impl PlannedNode {
    fn leaf(role: &str, ops: Vec<usize>) -> Self {
        Self {
            role: role.to_string(),
            ops,
            children: Vec::new(),
            id: None,
            mcids: Vec::new(),
        }
    }

    fn container(role: &str, children: Vec<PlannedNode>) -> Self {
        Self {
            role: role.to_string(),
            ops: Vec::new(),
            children,
            id: None,
            mcids: Vec::new(),
        }
    }

    fn assign_ids(&mut self, document: &mut Document) {
        self.id = Some(document.new_object_id());
        for child in &mut self.children {
            child.assign_ids(document);
        }
    }

    fn assign_mcids(
        &mut self,
        next: &mut i64,
        parent_entries: &mut Vec<ObjectId>,
        page_ops: &mut HashMap<usize, (i64, String)>,
    ) {
        if self.children.is_empty() {
            let id = self.id.expect("node ids are assigned before mcids");
            for &op in &self.ops {
                if page_ops.contains_key(&op) {
                    continue;
                }
                let mcid = *next;
                *next += 1;
                self.mcids.push(mcid);
                parent_entries.push(id);
                page_ops.insert(op, (mcid, self.role.clone()));
            }
        } else {
            for child in &mut self.children {
                child.assign_mcids(next, parent_entries, page_ops);
            }
        }
    }
}

struct Line {
    y: f32,
    x: f32,
    size: f32,
    text: String,
    ops: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq)]
enum LineKind {
    None,
    Heading,
    Paragraph,
    List,
}

fn is_list_line(text: &str) -> bool {
    let trimmed = text.trim_start();
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if matches!(first, '•' | '·' | '▪' | '◦' | '‣' | '-' | '–' | '—' | '*') {
        return chars.next().is_some_and(|c| c.is_whitespace());
    }
    if first.is_ascii_digit() {
        let rest = trimmed.trim_start_matches(|c: char| c.is_ascii_digit());
        if let Some(after) = rest.strip_prefix('.').or_else(|| rest.strip_prefix(')')) {
            return after.chars().next().is_some_and(|c| c.is_whitespace());
        }
    }
    false
}

fn heading_role(size: f32, body: f32) -> Option<&'static str> {
    if body <= 0.0 || size <= 0.0 {
        return None;
    }
    let ratio = size / body;
    if ratio >= 1.6 {
        Some("H1")
    } else if ratio >= 1.3 {
        Some("H2")
    } else if ratio >= 1.15 {
        Some("H3")
    } else {
        None
    }
}

fn body_size(lines: &[Line]) -> Option<f32> {
    let mut counts: HashMap<i32, usize> = HashMap::new();
    for line in lines {
        let key = (line.size * 10.0).round() as i32;
        *counts.entry(key).or_default() += line.text.chars().count().max(1);
    }
    let mut best: Option<(i32, usize)> = None;
    for (key, count) in counts {
        match best {
            Some((best_key, best_count))
                if best_count > count || (best_count == count && best_key <= key) => {}
            _ => best = Some((key, count)),
        }
    }
    best.map(|(key, _)| key as f32 / 10.0)
}

fn lines_from_runs(runs: Vec<crate::editor::textlocate::RawRun>) -> Vec<Line> {
    let mut sorted = runs;
    sorted.sort_by(|a, b| {
        b.page_origin
            .1
            .partial_cmp(&a.page_origin.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                a.page_origin
                    .0
                    .partial_cmp(&b.page_origin.0)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    let mut lines: Vec<Line> = Vec::new();
    for run in sorted {
        let y = run.page_origin.1;
        let x = run.page_origin.0;
        let size = run.font_size.abs();
        if let Some(line) = lines.last_mut() {
            let tolerance = (0.35 * line.size.max(size)).max(1.0);
            if (line.y - y).abs() <= tolerance {
                if x < line.x {
                    line.x = x;
                }
                line.text.push_str(&run.text);
                line.size = line.size.max(size);
                if !line.ops.contains(&run.id.op_index) {
                    line.ops.push(run.id.op_index);
                }
                continue;
            }
        }
        lines.push(Line {
            y,
            x,
            size,
            text: run.text,
            ops: vec![run.id.op_index],
        });
    }
    lines
}

fn plan_page_nodes(
    lines: &[Line],
    body: Option<f32>,
    figure_ops: Vec<usize>,
    counts: &mut AutotagCounts,
) -> Vec<PlannedNode> {
    let mut nodes: Vec<PlannedNode> = Vec::new();
    let mut prev_y: Option<f32> = None;
    let mut prev_size = 0.0f32;
    let mut prev_kind = LineKind::None;

    for line in lines {
        let heading = body.and_then(|body| heading_role(line.size, body));
        if let Some(role) = heading {
            let merge = prev_kind == LineKind::Heading
                && prev_y.is_some_and(|py| py - line.y <= 1.5 * line.size)
                && nodes.last().is_some_and(|node| node.role == role);
            if merge {
                if let Some(last) = nodes.last_mut() {
                    last.ops.extend(line.ops.iter().copied());
                }
            } else {
                nodes.push(PlannedNode::leaf(role, line.ops.clone()));
                counts.headings += 1;
            }
            prev_kind = LineKind::Heading;
        } else if is_list_line(&line.text) {
            let paragraph = PlannedNode::leaf("P", line.ops.clone());
            let lbody = PlannedNode::container("LBody", vec![paragraph]);
            let item = PlannedNode::container("LI", vec![lbody]);
            let continues = prev_kind == LineKind::List
                && prev_y.is_some_and(|py| py - line.y <= 1.7 * line.size);
            if continues && nodes.last().is_some_and(|node| node.role == "L") {
                if let Some(last) = nodes.last_mut() {
                    last.children.push(item);
                }
            } else {
                nodes.push(PlannedNode::container("L", vec![item]));
            }
            counts.list_items += 1;
            prev_kind = LineKind::List;
        } else {
            let continues = prev_kind == LineKind::Paragraph
                && prev_y.is_some_and(|py| py - line.y <= 1.5 * line.size.max(prev_size))
                && (line.size - prev_size).abs() <= 0.75;
            if continues && nodes.last().is_some_and(|node| node.role == "P") {
                if let Some(last) = nodes.last_mut() {
                    last.ops.extend(line.ops.iter().copied());
                }
            } else {
                nodes.push(PlannedNode::leaf("P", line.ops.clone()));
                counts.paragraphs += 1;
            }
            prev_kind = LineKind::Paragraph;
        }
        prev_y = Some(line.y);
        prev_size = line.size;
    }

    for op in figure_ops {
        nodes.push(PlannedNode::leaf("Figure", vec![op]));
        counts.figures += 1;
    }
    nodes
}

fn image_ops(document: &Document, page_id: ObjectId, operations: &[Operation]) -> Vec<usize> {
    let Some(resources) = crate::editor::textlocate::effective_resources(document, page_id) else {
        return Vec::new();
    };
    let Some(xobjects_entry) = resources.get(b"XObject").ok() else {
        return Vec::new();
    };
    let Ok((_, resolved)) = document.dereference(xobjects_entry) else {
        return Vec::new();
    };
    let Ok(xobjects) = resolved.as_dict() else {
        return Vec::new();
    };
    let mut ops = Vec::new();
    for (index, operation) in operations.iter().enumerate() {
        if operation.operator != "Do" {
            continue;
        }
        let Some(name) = operation.operands.first().and_then(|o| o.as_name().ok()) else {
            continue;
        };
        let Ok(entry) = xobjects.get(name) else {
            continue;
        };
        let Ok((_, value)) = document.dereference(entry) else {
            continue;
        };
        if let Ok(stream) = value.as_stream() {
            if stream
                .dict
                .get(b"Subtype")
                .ok()
                .and_then(|o| o.as_name().ok())
                == Some(b"Image")
            {
                ops.push(index);
            }
        }
    }
    ops
}

fn build_element_objects(
    document: &mut Document,
    node: &PlannedNode,
    parent: Option<ObjectId>,
    page_id: ObjectId,
) {
    let id = node
        .id
        .expect("node ids are assigned before objects are built");
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"StructElem".to_vec()));
    dict.set("S", Object::Name(node.role.as_bytes().to_vec()));
    if let Some(parent) = parent {
        dict.set("P", Object::Reference(parent));
    }
    dict.set("Pg", Object::Reference(page_id));
    if node.children.is_empty() {
        let mut kids: Vec<Object> = node
            .mcids
            .iter()
            .map(|mcid| Object::Integer(*mcid))
            .collect();
        let k = if kids.len() == 1 {
            kids.remove(0)
        } else {
            Object::Array(kids)
        };
        dict.set("K", k);
    } else {
        let mut kids = Vec::with_capacity(node.children.len());
        for child in &node.children {
            build_element_objects(document, child, Some(id), page_id);
            kids.push(Object::Reference(child.id.expect("child ids are assigned")));
        }
        let k = if kids.len() == 1 {
            kids.remove(0)
        } else {
            Object::Array(kids)
        };
        dict.set("K", k);
    }
    document.objects.insert(id, Object::Dictionary(dict));
}

/// Runs the deterministic autotag heuristics over every page and returns the new PDF bytes
/// plus the summary (P3.15.3, design D6).
///
/// Only what the heuristics justify is tagged: headings by font size relative to the page's
/// body size, baseline-grouped body lines as paragraphs, bullet/number-led lines as list
/// items, and image XObjects as figures. Text inside Form XObjects, figures without an
/// alternate text, and unreadable pages are reported in `left_untagged`; the document is
/// never declared accessible. A document that already has a `/StructTreeRoot` is refused
/// rather than overwritten, and a page with nothing to tag writes nothing.
pub fn autotag_in_bytes(bytes: &[u8]) -> Result<(Vec<u8>, AutotagSummary), AppError> {
    let mut document = Document::load_mem(bytes)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
    if structure_root(&document).is_some() {
        return Err(AppError::Other(
            "this document already has a tag tree".to_string(),
        ));
    }

    let pages: Vec<ObjectId> = document.get_pages().values().copied().collect();
    let root_id = document.new_object_id();
    let mut root_children: Vec<ObjectId> = Vec::new();
    let mut nums: Vec<(i64, Vec<ObjectId>)> = Vec::new();
    let mut counts = AutotagCounts::default();
    let mut total_form_runs = 0usize;
    let mut total_refused_forms = 0usize;
    let mut skipped_pages = 0usize;

    for (page_index, &page_id) in pages.iter().enumerate() {
        let content = match crate::editor::textlocate::decoded_content(&document, page_id) {
            Ok(content) => content,
            Err(_) => {
                skipped_pages += 1;
                continue;
            }
        };
        let runs = match crate::editor::textlocate::locate_runs(&document, page_id) {
            Ok(runs) => runs,
            Err(_) => {
                skipped_pages += 1;
                continue;
            }
        };
        let mut text_runs = Vec::new();
        for run in runs {
            if run.xobject_refusal.is_some() {
                total_refused_forms += 1;
                continue;
            }
            if !run.id.xobject_path.is_empty() {
                if !run.text.trim().is_empty() {
                    total_form_runs += 1;
                }
                continue;
            }
            if run.text.trim().is_empty() || run.font_size == 0.0 {
                continue;
            }
            text_runs.push(run);
        }
        let lines = lines_from_runs(text_runs);
        let body = body_size(&lines);
        let figure_ops = image_ops(&document, page_id, &content.operations);
        let mut nodes = plan_page_nodes(&lines, body, figure_ops, &mut counts);
        if nodes.is_empty() {
            continue;
        }

        for node in &mut nodes {
            node.assign_ids(&mut document);
        }
        let mut next_mcid = 0i64;
        let mut parent_entries: Vec<ObjectId> = Vec::new();
        let mut page_ops: HashMap<usize, (i64, String)> = HashMap::new();
        for node in &mut nodes {
            node.assign_mcids(&mut next_mcid, &mut parent_entries, &mut page_ops);
        }

        let mut wrapped: Vec<Operation> = Vec::with_capacity(content.operations.len());
        for (index, operation) in content.operations.into_iter().enumerate() {
            if let Some((mcid, role)) = page_ops.get(&index) {
                let mut tag = Dictionary::new();
                tag.set("MCID", Object::Integer(*mcid));
                wrapped.push(Operation::new(
                    "BDC",
                    vec![
                        Object::Name(role.as_bytes().to_vec()),
                        Object::Dictionary(tag),
                    ],
                ));
                wrapped.push(operation);
                wrapped.push(Operation::new("EMC", vec![]));
                continue;
            }
            wrapped.push(operation);
        }
        let encoded = Content {
            operations: wrapped,
        }
        .encode()
        .map_err(|error| AppError::Other(format!("could not re-encode page content: {error}")))?;
        document
            .change_page_content(page_id, encoded)
            .map_err(|error| AppError::Other(format!("could not replace page content: {error}")))?;

        let struct_parents = page_index as i64;
        if let Ok(page_dict) = document
            .get_object_mut(page_id)
            .and_then(Object::as_dict_mut)
        {
            page_dict.set("StructParents", Object::Integer(struct_parents));
        }

        for node in &nodes {
            build_element_objects(&mut document, node, Some(root_id), page_id);
            root_children.push(node.id.expect("node ids are assigned"));
        }
        nums.push((struct_parents, parent_entries));
    }

    if root_children.is_empty() {
        return Err(AppError::Other(
            "autotag found no text or images it could tag".to_string(),
        ));
    }

    let mut root = Dictionary::new();
    root.set("Type", Object::Name(b"StructElem".to_vec()));
    root.set("S", Object::Name(b"Document".to_vec()));
    let root_k = if root_children.len() == 1 {
        Object::Reference(root_children[0])
    } else {
        Object::Array(root_children.into_iter().map(Object::Reference).collect())
    };
    root.set("K", root_k);
    document.objects.insert(root_id, Object::Dictionary(root));

    let mut nums_objects = Vec::new();
    for (key, entries) in nums {
        nums_objects.push(Object::Integer(key));
        nums_objects.push(Object::Array(
            entries.into_iter().map(Object::Reference).collect(),
        ));
    }
    let parent_tree_id = document.new_object_id();
    let mut parent_tree = Dictionary::new();
    parent_tree.set("Nums", Object::Array(nums_objects));
    document
        .objects
        .insert(parent_tree_id, Object::Dictionary(parent_tree));

    let struct_root_id = document.new_object_id();
    let mut struct_root = Dictionary::new();
    struct_root.set("Type", Object::Name(b"StructTreeRoot".to_vec()));
    struct_root.set("K", Object::Reference(root_id));
    struct_root.set("ParentTree", Object::Reference(parent_tree_id));
    document
        .objects
        .insert(struct_root_id, Object::Dictionary(struct_root));

    let catalog_id = document
        .trailer
        .get(b"Root")
        .ok()
        .and_then(|object| object.as_reference().ok())
        .ok_or_else(|| AppError::Other("the PDF has no catalog".to_string()))?;
    match document
        .get_object_mut(catalog_id)
        .and_then(Object::as_dict_mut)
    {
        Ok(catalog) => {
            catalog.set("StructTreeRoot", Object::Reference(struct_root_id));
        }
        Err(_) => {
            return Err(AppError::Other(
                "the PDF catalog is not a dictionary".to_string(),
            ))
        }
    }

    document.renumber_objects();
    document.compress();
    let mut out = Vec::new();
    document
        .save_to(&mut out)
        .map_err(|error| AppError::Other(format!("could not write PDF: {error}")))?;
    let tree = read_tree(&out)?;
    if !tree.has_tree {
        return Err(AppError::Other(
            "autotag wrote a tree that could not be read back".to_string(),
        ));
    }

    let mut left_untagged = Vec::new();
    if total_form_runs > 0 {
        left_untagged.push(format!(
            "{total_form_runs} text run(s) inside Form XObjects were left untagged"
        ));
    }
    if total_refused_forms > 0 {
        left_untagged.push(format!(
            "{total_refused_forms} form(s) could not be read and were left untagged"
        ));
    }
    if counts.figures > 0 {
        left_untagged.push(format!(
            "{} figure(s) have no alternate text (/Alt) — add it in the panel",
            counts.figures
        ));
    }
    if skipped_pages > 0 {
        left_untagged.push(format!(
            "{skipped_pages} page(s) could not be read and were left untagged"
        ));
    }

    Ok((
        out,
        AutotagSummary {
            headings: counts.headings,
            paragraphs: counts.paragraphs,
            list_items: counts.list_items,
            figures: counts.figures,
            left_untagged,
        },
    ))
}

/// Runs autotag and writes the result to a new sibling copy (P3.15.3, design D10).
///
/// The original is only read; the returned tree is read from the written bytes.
pub fn autotag_to<F>(source: &Path, target: &Path, exists: F) -> Result<AutotagOutcome, AppError>
where
    F: Fn(&Path) -> bool,
{
    let source_bytes = std::fs::read(source)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
    let (bytes, summary) = autotag_in_bytes(&source_bytes)?;
    let final_path = if exists(target) {
        crate::editor::save::next_edited_path(target, exists)?
    } else {
        target.to_path_buf()
    };
    crate::editor::save::write_atomically(&final_path, &bytes)?;
    let written = std::fs::read(&final_path).map_err(|error| {
        AppError::Other(format!("could not read {}: {error}", final_path.display()))
    })?;
    Ok(AutotagOutcome {
        path: final_path.to_string_lossy().to_string(),
        tree: read_tree(&written)?,
        summary,
    })
}

// ---------------------------------------------------------------------------------------------
// P3.15.4 — the accessibility checker, its HTML report, and the pending /Lang /Title /Alt edits
// ---------------------------------------------------------------------------------------------

/// One accessibility checker finding (P3.15.4, design D7). `code` is the stable check code.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckFinding {
    pub code: String,
    /// `error`, `warning` or `info`.
    pub severity: String,
    /// 0-based page index when the finding is about one page.
    pub page: Option<u32>,
    /// The object the finding names (Catalog, Figure, Table, form field, page).
    pub object: String,
    /// Why the finding matters to a screen-reader user.
    pub message: String,
}

/// A check that could not be assessed. Reported as "not checked", never as a pass (D7/D11).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckNotAssessed {
    pub code: String,
    pub message: String,
}

/// The result of the on-demand accessibility checker (P3.15.4, design D7).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessibilityCheck {
    /// The document's current `/Lang`, when set.
    pub lang: Option<String>,
    /// The document's current `/Info /Title`, when set.
    pub title: Option<String>,
    pub findings: Vec<CheckFinding>,
    pub not_checked: Vec<CheckNotAssessed>,
}

/// An `/Alt` edit for one tag-tree node.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AltEdit {
    pub node_id: usize,
    pub alt: String,
}

/// The pending accessibility edits written together in one new copy (P3.15.4, design D9).
#[derive(Debug, Clone, PartialEq, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessibilityChanges {
    #[serde(default)]
    pub lang: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub alt: Vec<AltEdit>,
}

/// The outcome of saving the pending accessibility edits: the new copy, its tree and its check.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessibilitySaveOutcome {
    pub path: String,
    pub tree: AccessibilityTree,
    pub check: AccessibilityCheck,
}

/// Where the HTML accessibility report was written.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessibilityReportOutcome {
    pub path: String,
}

fn catalog_string(document: &Document, key: &[u8]) -> Option<String> {
    let catalog = document.catalog().ok()?;
    let value = catalog.get(key).ok()?;
    let (_, resolved) = document.dereference(value).ok()?;
    string_object(resolved)
}

fn info_string(document: &Document, key: &[u8]) -> Option<String> {
    let info = document.trailer.get(b"Info").ok()?;
    let (_, resolved) = document.dereference(info).ok()?;
    let dict = resolved.as_dict().ok()?;
    let value = dict.get(key).ok()?;
    let (_, value) = document.dereference(value).ok()?;
    string_object(value)
}

fn non_blank(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

fn check_tree_findings(node: &TagNode, findings: &mut Vec<CheckFinding>) {
    match node.role.as_str() {
        "Figure" if node.alt.as_deref().map(str::trim).unwrap_or("").is_empty() => {
            findings.push(CheckFinding {
                code: "NO_ALT".to_string(),
                severity: "error".to_string(),
                page: node.content.first().map(|item| item.page),
                object: format!("Figure: {}", node.preview),
                message: "A figure has no alternate text (/Alt); a screen reader cannot describe \
                          its content."
                    .to_string(),
            });
        }
        "Table" if !has_header_descendant(node) => {
            findings.push(CheckFinding {
                code: "NO_TABLE_HEADER".to_string(),
                severity: "warning".to_string(),
                page: node.content.first().map(|item| item.page),
                object: "Table".to_string(),
                message: "A table has no header cell (/TH); a screen reader cannot announce its \
                          columns."
                    .to_string(),
            });
        }
        _ => {}
    }
    for child in &node.children {
        check_tree_findings(child, findings);
    }
}

fn has_header_descendant(node: &TagNode) -> bool {
    node.children
        .iter()
        .any(|child| matches!(child.role.as_str(), "TH" | "THead") || has_header_descendant(child))
}

fn page_of_widget(document: &Document, dict: &Dictionary) -> Option<u32> {
    let page_id = dict
        .get(b"P")
        .ok()
        .and_then(|object| object.as_reference().ok())
        .or_else(|| {
            dict.get(b"Kids")
                .ok()
                .and_then(|kids| document.dereference(kids).ok())
                .and_then(|(_, kids)| kids.as_array().ok())
                .and_then(|kids| kids.first())
                .and_then(|kid| kid.as_reference().ok())
                .and_then(|kid_id| {
                    element_dict(document, kid_id)
                        .and_then(|kid| kid.get(b"P").ok())
                        .and_then(|object| object.as_reference().ok())
                })
        })?;
    document
        .get_pages()
        .iter()
        .find(|(_, id)| **id == page_id)
        .map(|(number, _)| number - 1)
}

fn walk_form_fields(
    document: &Document,
    entry: &Object,
    prefix: &str,
    findings: &mut Vec<CheckFinding>,
) {
    let Ok(id) = entry.as_reference() else {
        return;
    };
    let Some(dict) = element_dict(document, id) else {
        return;
    };
    let segment = dict
        .get(b"T")
        .ok()
        .and_then(|object| document.dereference(object).ok())
        .and_then(|(_, resolved)| string_object(resolved));
    let name = match (prefix.is_empty(), segment) {
        (true, Some(segment)) => segment,
        (true, None) => String::new(),
        (false, Some(segment)) => format!("{prefix}.{segment}"),
        (false, None) => prefix.to_string(),
    };
    let has_label = dict
        .get(b"TU")
        .ok()
        .and_then(|object| document.dereference(object).ok())
        .and_then(|(_, resolved)| string_object(resolved))
        .is_some_and(|label| !label.trim().is_empty());
    let is_widget = dict
        .get(b"Subtype")
        .ok()
        .and_then(|object| object.as_name().ok())
        .is_some_and(|name| name == b"Widget");
    if !is_widget && !name.is_empty() && !has_label {
        findings.push(CheckFinding {
            code: "NO_FORM_LABEL".to_string(),
            severity: "warning".to_string(),
            page: page_of_widget(document, dict),
            object: format!("Form field: {name}"),
            message: "A form field has no label (/TU); a screen reader cannot say what input it \
                      expects."
                .to_string(),
        });
    }
    let kids = dict
        .get(b"Kids")
        .ok()
        .and_then(|object| document.dereference(object).ok())
        .and_then(|(_, resolved)| resolved.as_array().ok().cloned())
        .unwrap_or_default();
    for kid in kids {
        walk_form_fields(document, &kid, &name, findings);
    }
}

fn form_label_findings(document: &Document) -> Vec<CheckFinding> {
    let mut findings = Vec::new();
    let Some(catalog) = document.catalog().ok() else {
        return findings;
    };
    let Some(form) = catalog
        .get(b"AcroForm")
        .ok()
        .and_then(|object| document.dereference(object).ok())
        .and_then(|(_, resolved)| resolved.as_dict().ok())
    else {
        return findings;
    };
    let fields = form
        .get(b"Fields")
        .ok()
        .and_then(|object| document.dereference(object).ok())
        .and_then(|(_, resolved)| resolved.as_array().ok().cloned())
        .unwrap_or_default();
    for field in fields {
        walk_form_fields(document, &field, "", &mut findings);
    }
    findings
}

fn reading_order_findings(document: &Document, tree: &AccessibilityTree) -> Vec<CheckFinding> {
    if !tree.has_tree {
        return Vec::new();
    }
    let mut positions: HashMap<(u32, i64), (f32, f32)> = HashMap::new();
    for (&page_number, &page_id) in document.get_pages().iter() {
        let Ok(runs) = crate::editor::textlocate::locate_runs(document, page_id) else {
            continue;
        };
        for run in runs {
            if run.xobject_refusal.is_some()
                || !run.id.xobject_path.is_empty()
                || run.text.trim().is_empty()
            {
                continue;
            }
            for marked in &run.marked_content {
                if let Some(mcid) = marked.mcid {
                    positions
                        .entry((page_number - 1, mcid))
                        .or_insert((run.origin.0, run.origin.1));
                }
            }
        }
    }

    let mut leaves: Vec<&TagNode> = Vec::new();
    fn collect<'a>(node: &'a TagNode, leaves: &mut Vec<&'a TagNode>) {
        if node.reading_position.is_some() {
            leaves.push(node);
        }
        for child in &node.children {
            collect(child, leaves);
        }
    }
    if let Some(root) = &tree.root {
        collect(root, &mut leaves);
    }
    leaves.sort_by_key(|node| node.reading_position);

    let page_count = document.get_pages().len() as u32;
    let tolerance = 2.0f32;
    let mut findings = Vec::new();
    for page in 0..page_count {
        let mut ordered: Vec<(f32, f32)> = Vec::new();
        for node in &leaves {
            let Some(item) = node.content.iter().find(|item| item.page == page) else {
                continue;
            };
            if let Some(&(x, y)) = positions.get(&(item.page, item.mcid)) {
                ordered.push((x, y));
            }
        }
        let mut disagrees = false;
        for pair in ordered.windows(2) {
            let (cur_x, cur_y) = pair[0];
            let (next_x, next_y) = pair[1];
            if next_y > cur_y + tolerance
                || ((next_y - cur_y).abs() <= tolerance && next_x < cur_x - tolerance)
            {
                disagrees = true;
                break;
            }
        }
        if disagrees {
            findings.push(CheckFinding {
                code: "READING_ORDER".to_string(),
                severity: "warning".to_string(),
                page: Some(page),
                object: format!("Page {}", page + 1),
                message: "The reading order does not follow the page layout order; a screen \
                          reader may read this page out of order."
                    .to_string(),
            });
        }
    }
    findings
}

/// Runs the named accessibility checks against an already-loaded document (P3.15.4, D7).
///
/// Each finding is a named check code; checks that cannot decide are listed as "not checked"
/// rather than reported as passes.
pub fn check_of(document: &Document) -> AccessibilityCheck {
    let lang = non_blank(catalog_string(document, b"Lang"));
    let title = non_blank(info_string(document, b"Title"));
    let mut findings = Vec::new();
    if lang.is_none() {
        findings.push(CheckFinding {
            code: "NO_LANG".to_string(),
            severity: "error".to_string(),
            page: None,
            object: "Catalog".to_string(),
            message: "The document declares no language (/Lang); a screen reader does not know \
                      how to pronounce its text."
                .to_string(),
        });
    }
    if title.is_none() {
        findings.push(CheckFinding {
            code: "NO_TITLE".to_string(),
            severity: "warning".to_string(),
            page: None,
            object: "Document information".to_string(),
            message: "The document has no title (/Info /Title); a reader has no name for it."
                .to_string(),
        });
    }
    let tree = tree_of(document);
    if !tree.has_tree {
        findings.push(CheckFinding {
            code: "NO_TAGS".to_string(),
            severity: "error".to_string(),
            page: None,
            object: "Document".to_string(),
            message: "The document has no tag tree (/StructTreeRoot); a screen reader cannot \
                      follow its structure."
                .to_string(),
        });
    } else if let Some(root) = &tree.root {
        check_tree_findings(root, &mut findings);
    }
    findings.extend(form_label_findings(document));
    findings.extend(reading_order_findings(document, &tree));

    let not_checked = vec![
        CheckNotAssessed {
            code: "CONTRAST".to_string(),
            message: "Contrast is not checked: DocuPro does not assess colour contrast."
                .to_string(),
        },
        CheckNotAssessed {
            code: "SCREEN_READER".to_string(),
            message: "Screen-reader simulation is not checked: DocuPro does not simulate a \
                      screen reader."
                .to_string(),
        },
    ];
    AccessibilityCheck {
        lang,
        title,
        findings,
        not_checked,
    }
}

/// Runs the accessibility checker on PDF bytes.
pub fn check_in_bytes(bytes: &[u8]) -> Result<AccessibilityCheck, AppError> {
    let document = Document::load_mem(bytes)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
    Ok(check_of(&document))
}

/// Applies the pending `/Lang`, `/Title` and `/Alt` edits to PDF bytes (P3.15.4, D9).
///
/// The edits are one change set: the caller writes the returned bytes once. Nothing is written
/// when the change set is empty, and a node that is not a structure element refuses.
pub fn apply_changes_in_bytes(
    bytes: &[u8],
    changes: &AccessibilityChanges,
) -> Result<Vec<u8>, AppError> {
    let mut document = Document::load_mem(bytes)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
    let mut changed = false;

    if let Some(lang) = changes
        .lang
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let catalog_id = document
            .trailer
            .get(b"Root")
            .ok()
            .and_then(|object| object.as_reference().ok())
            .ok_or_else(|| AppError::Other("the PDF has no catalog".to_string()))?;
        let catalog = document
            .get_object_mut(catalog_id)
            .and_then(Object::as_dict_mut)
            .map_err(|_| AppError::Other("the PDF catalog is not a dictionary".to_string()))?;
        catalog.set("Lang", Object::string_literal(lang));
        changed = true;
    }

    if let Some(title) = changes
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let info_id = match document.trailer.get(b"Info").ok() {
            Some(Object::Reference(id)) => Some(*id),
            _ => None,
        };
        if let Some(id) = info_id {
            let info = document
                .get_object_mut(id)
                .and_then(Object::as_dict_mut)
                .map_err(|_| {
                    AppError::Other("the document Info is not a dictionary".to_string())
                })?;
            info.set("Title", Object::string_literal(title));
        } else {
            let id = document.new_object_id();
            let mut info = Dictionary::new();
            info.set("Title", Object::string_literal(title));
            document.objects.insert(id, Object::Dictionary(info));
            document.trailer.set("Info", Object::Reference(id));
        }
        changed = true;
    }

    if !changes.alt.is_empty() {
        let (tree, objects) = tree_with_objects(&document);
        if !tree.has_tree {
            return Err(AppError::Other(
                "this document has no tag tree to edit alternate text on".to_string(),
            ));
        }
        for edit in &changes.alt {
            let alt = edit.alt.trim();
            if alt.is_empty() {
                return Err(AppError::Other(
                    "alternate text cannot be blank".to_string(),
                ));
            }
            let Some(element_id) = objects.get(edit.node_id).and_then(|object| *object) else {
                return Err(AppError::Other(format!(
                    "node {} is not a structure element that can carry /Alt",
                    edit.node_id
                )));
            };
            let dict = document
                .get_object_mut(element_id)
                .and_then(Object::as_dict_mut)
                .map_err(|_| {
                    AppError::Other("the structure element is not a dictionary".to_string())
                })?;
            if !dict.has(b"S") {
                return Err(AppError::Other(format!(
                    "node {} is not a structure element that can carry /Alt",
                    edit.node_id
                )));
            }
            dict.set("Alt", Object::string_literal(alt));
            changed = true;
        }
    }

    if !changed {
        return Err(AppError::Other(
            "no accessibility changes to save".to_string(),
        ));
    }

    document.renumber_objects();
    document.compress();
    let mut out = Vec::new();
    document
        .save_to(&mut out)
        .map_err(|error| AppError::Other(format!("could not write PDF: {error}")))?;
    Ok(out)
}

/// Applies the pending accessibility edits and writes one new sibling copy (P3.15.4, D9/D10).
pub fn save_changes_to<F>(
    source: &Path,
    target: &Path,
    changes: &AccessibilityChanges,
    exists: F,
) -> Result<AccessibilitySaveOutcome, AppError>
where
    F: Fn(&Path) -> bool,
{
    let source_bytes = std::fs::read(source)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
    let bytes = apply_changes_in_bytes(&source_bytes, changes)?;
    let final_path = if exists(target) {
        crate::editor::save::next_edited_path(target, exists)?
    } else {
        target.to_path_buf()
    };
    crate::editor::save::write_atomically(&final_path, &bytes)?;
    let written = std::fs::read(&final_path).map_err(|error| {
        AppError::Other(format!("could not read {}: {error}", final_path.display()))
    })?;
    Ok(AccessibilitySaveOutcome {
        path: final_path.to_string_lossy().to_string(),
        tree: read_tree(&written)?,
        check: check_in_bytes(&written)?,
    })
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Builds the self-contained HTML accessibility report (P3.15.4, design D8).
///
/// No scripts and no external references: the report is a plain file beside the document.
pub fn build_report_html(
    check: &AccessibilityCheck,
    document_name: &str,
    generated_at: i64,
) -> String {
    let date = crate::editor::signature::report::format_timestamp(generated_at);
    let mut html = String::new();
    html.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    html.push_str(&format!(
        "<title>Accessibility check report — {}</title>\n",
        escape_html(document_name)
    ));
    html.push_str(
        "<style>body{font-family:system-ui,sans-serif;margin:2rem;line-height:1.5}\
         h1{font-size:1.5rem}h2{font-size:1.15rem;margin-top:1.5rem}\
         .code{font-family:ui-monospace,monospace;font-weight:600}\
         .page{color:#555}.severity{font-weight:600}ul{padding-left:1.25rem}</style>\n",
    );
    html.push_str("</head>\n<body>\n");
    html.push_str("<h1>Accessibility check report</h1>\n");
    html.push_str(&format!(
        "<p>Document: {}</p>\n",
        escape_html(document_name)
    ));
    html.push_str(&format!("<p>Generated: {}</p>\n", escape_html(&date)));
    html.push_str("<h2>Findings</h2>\n");
    if check.findings.is_empty() {
        html.push_str("<p>No findings from DocuPro's checks.</p>\n");
    } else {
        for (severity, label) in [
            ("error", "Errors"),
            ("warning", "Warnings"),
            ("info", "Info"),
        ] {
            let matching: Vec<&CheckFinding> = check
                .findings
                .iter()
                .filter(|finding| finding.severity == severity)
                .collect();
            if matching.is_empty() {
                continue;
            }
            html.push_str(&format!("<h3>{} ({})</h3>\n<ul>\n", label, matching.len()));
            for finding in matching {
                let page = finding
                    .page
                    .map(|page| format!(" <span class=\"page\">page {}</span>", page + 1))
                    .unwrap_or_default();
                html.push_str(&format!(
                    "<li><span class=\"code\">{}</span> <span class=\"severity\">{}</span>{}: \
                     <strong>{}</strong> — {}</li>\n",
                    escape_html(&finding.code),
                    escape_html(&finding.severity),
                    page,
                    escape_html(&finding.object),
                    escape_html(&finding.message),
                ));
            }
            html.push_str("</ul>\n");
        }
    }
    html.push_str("<h2>Not checked</h2>\n<ul>\n");
    for item in &check.not_checked {
        html.push_str(&format!(
            "<li><span class=\"code\">{}</span> Not checked: {}</li>\n",
            escape_html(&item.code),
            escape_html(&item.message)
        ));
    }
    html.push_str("</ul>\n");
    html.push_str(
        "<p>This report lists DocuPro's own checks. It does not certify the document as \
         accessible, and makes no PDF/UA or WCAG claim.</p>\n",
    );
    html.push_str("</body>\n</html>\n");
    html
}

/// The path an accessibility report takes beside its document, without overwriting one already
/// there.
pub fn report_path_beside<F>(document_path: &Path, exists: F) -> std::path::PathBuf
where
    F: Fn(&Path) -> bool,
{
    let stem = document_path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("document");
    let parent = document_path.parent().unwrap_or_else(|| Path::new("."));
    let base = format!("{stem} accessibility report");
    let mut candidate = parent.join(format!("{base}.html"));
    let mut copy = 2usize;
    while exists(&candidate) {
        candidate = parent.join(format!("{base} ({copy}).html"));
        copy += 1;
    }
    candidate
}

/// Writes the accessibility report as a self-contained HTML file beside the document
/// (P3.15.4, design D8). The document itself is only read.
pub fn export_report_to<F>(
    document_path: &Path,
    generated_at: i64,
    exists: F,
) -> Result<AccessibilityReportOutcome, AppError>
where
    F: Fn(&Path) -> bool,
{
    let bytes = std::fs::read(document_path)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
    let check = check_in_bytes(&bytes)?;
    let name = document_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("document")
        .to_string();
    let html = build_report_html(&check, &name, generated_at);
    let path = report_path_beside(document_path, exists);
    crate::editor::save::write_atomically(&path, html.as_bytes())?;
    Ok(AccessibilityReportOutcome {
        path: path.to_string_lossy().to_string(),
    })
}
