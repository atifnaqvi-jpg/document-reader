//! Page-structure operations: rotate, delete, extract, split, merge, reorder,
//! insert, combine, crop and page numbering.
//!
//! These use `lopdf`'s page tree directly rather than PDFium's `PdfPages` helper
//! methods. PDFium can do all of it (verified: `copy_page_from_document`,
//! `delete_page_at_index`, `tile_into_new_document` all public), but mixing two
//! writers over one document risks one library's in-memory changes clobbering the
//! other's on save. Since annotations must go through lopdf anyway (P2-D3), the
//! page tree follows the same writer and the PDFium path stays render-only.
//!
//! Rotation is the exception, and it is a real one: rotation is a *view*
//! property (`/Rotate` on the page), not a content rewrite, so it needs no
//! rasterisation and no PDFium involvement at all.

use lopdf::{dictionary, Dictionary, Document, Object, ObjectId};

use crate::model::AppError;

/// Rotates a page clockwise by `degrees`, which must be a multiple of 90.
///
/// `/Rotate` is cumulative and must stay in 0/90/180/270: a viewer is not
/// required to normalise an out-of-range value, and `359` would render
/// unpredictably. Existing rotation is read and advanced, so rotating twice
/// returns to the original rather than snapping to a fixed value.
pub fn rotate_page(
    document: &mut Document,
    page_id: ObjectId,
    degrees: i64,
) -> Result<i64, AppError> {
    let normalised = normalise_rotation(degrees)?;

    let current = current_rotation(document, page_id)?;
    let next = (current + normalised).rem_euclid(360);

    document
        .get_object_mut(page_id)
        .map_err(|error| AppError::Other(format!("page unreadable: {error}")))?
        .as_dict_mut()
        .map_err(|error| AppError::Other(format!("page is not a dictionary: {error}")))?
        .set(b"Rotate", Object::Integer(next));

    Ok(next)
}

/// A page's `/Rotate` before a change, and whether the page stated it itself (U-3 §4).
///
/// The distinction matters because undo is a restore, not a reverse turn: a page that
/// inherited its angle states no `/Rotate` of its own, and writing the effective angle onto
/// the page would look right today while breaking the inheritance for every later change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RotationSnapshot {
    /// The effective angle the viewer showed, in 0/90/180/270.
    pub rotation: i64,
    /// True when the page dictionary held its own `/Rotate`; false when the angle came from
    /// an ancestor (or there was none, which reads as 0).
    pub explicit: bool,
}

/// A page dictionary's object reference, carried across a delete/restore pair (U-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageRef {
    pub number: u32,
    pub generation: u16,
}

impl From<ObjectId> for PageRef {
    fn from((number, generation): ObjectId) -> Self {
        Self { number, generation }
    }
}

impl From<PageRef> for ObjectId {
    fn from(page_ref: PageRef) -> Self {
        (page_ref.number, page_ref.generation)
    }
}

/// A page's position and state before `delete_pages` removed it (U-3).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovedPage {
    /// The 1-based position the page held before deletion.
    pub index: u32,
    /// The page's `/Rotate` before deletion.
    pub rotation: RotationSnapshot,
    /// The page dictionary's object reference, so a restore can find it again.
    pub page_ref: PageRef,
}

/// Reads a page's current rotation and whether that angle is stated on the page itself.
pub fn rotation_snapshot(
    document: &Document,
    page_id: ObjectId,
) -> Result<RotationSnapshot, AppError> {
    let rotation = current_rotation(document, page_id)?;
    let explicit = document
        .get_object(page_id)
        .map_err(|error| AppError::Other(format!("page unreadable: {error}")))?
        .as_dict()
        .map_err(|error| AppError::Other(format!("page is not a dictionary: {error}")))?
        .get(b"Rotate")
        .is_ok();
    Ok(RotationSnapshot { rotation, explicit })
}

/// Restores a page's `/Rotate` to the snapshot taken before a change (U-3).
///
/// An inherited prior angle is restored by removing any explicit `/Rotate` the change added:
/// writing the effective number onto the page would look the same today and stop the page
/// following its ancestor tomorrow.
pub fn restore_rotation(
    document: &mut Document,
    page_id: ObjectId,
    before: RotationSnapshot,
) -> Result<(), AppError> {
    let page = document
        .get_object_mut(page_id)
        .map_err(|error| AppError::Other(format!("page unreadable: {error}")))?
        .as_dict_mut()
        .map_err(|error| AppError::Other(format!("page is not a dictionary: {error}")))?;
    if before.explicit {
        page.set(b"Rotate", Object::Integer(before.rotation.rem_euclid(360)));
    } else {
        page.remove(b"Rotate");
    }
    Ok(())
}

pub fn current_rotation(document: &Document, page_id: ObjectId) -> Result<i64, AppError> {
    document
        .get_object(page_id)
        .map_err(|error| AppError::Other(format!("page unreadable: {error}")))?
        .as_dict()
        .map_err(|error| AppError::Other(format!("page is not a dictionary: {error}")))?;

    // `/Rotate` is an inheritable page attribute (ISO 32000-1 Table 30): a page that states none
    // takes the value from its ancestors, which is what the viewer and `content_box` resolve.
    let Some(value) =
        crate::editor::reflow::inherited_page_attribute(document, page_id, b"Rotate")?
    else {
        // Absent /Rotate anywhere in the chain means upright, which is the normal case.
        return Ok(0);
    };
    let (_, resolved) = document
        .dereference(&value)
        .map_err(|error| AppError::Other(format!("page /Rotate is unreadable: {error}")))?;
    Ok(resolved.as_i64().unwrap_or(0).rem_euclid(360))
}

/// Rejects anything that is not a quarter turn, rather than writing a value
/// viewers handle inconsistently.
pub fn normalise_rotation(degrees: i64) -> Result<i64, AppError> {
    if degrees % 90 != 0 {
        return Err(AppError::Other(format!(
            "rotation must be a multiple of 90 degrees, got {degrees}"
        )));
    }
    Ok(degrees.rem_euclid(360))
}

/// Deletes pages by 1-based number, as the UI shows them.
///
/// Deletion runs in descending order: deleting page 1 first would renumber every
/// later page, so a request to delete pages {1, 3} would remove what were
/// originally pages 1 and 4.
pub fn delete_pages(document: &mut Document, pages: &[u32]) -> Result<usize, AppError> {
    delete_pages_recording(document, pages).map(|removed| removed.len())
}

/// Deletes pages by 1-based number and reports what each one was, for undo (U-3).
///
/// The returned descriptors are in reading order. Deletion itself runs descending so a lower
/// number keeps meaning the page it named before any removal.
pub fn delete_pages_recording(
    document: &mut Document,
    pages: &[u32],
) -> Result<Vec<RemovedPage>, AppError> {
    let total = document.get_pages().len() as u32;
    if pages.len() as u32 >= total {
        return Err(AppError::Other(
            "cannot delete every page in a document".to_string(),
        ));
    }

    let mut unique: Vec<u32> = pages.to_vec();
    unique.sort_unstable();
    unique.dedup();
    unique.reverse();

    for &number in &unique {
        if number == 0 || number > total {
            return Err(AppError::Other(format!(
                "page {number} is out of range (document has {total} pages)"
            )));
        }
    }

    let mut removed = Vec::with_capacity(unique.len());
    for number in unique {
        let page_id = *document
            .get_pages()
            .get(&number)
            .ok_or_else(|| AppError::Other(format!("page {number} is out of range")))?;
        let rotation = rotation_snapshot(document, page_id)?;
        unlink_page(document, page_id)?;
        removed.push(RemovedPage {
            index: number,
            rotation,
            page_ref: PageRef::from(page_id),
        });
    }
    removed.reverse();
    Ok(removed)
}

/// Re-inserts a deleted page at its prior 1-based index with its prior rotation (U-3).
///
/// The page object must still exist in the document: deletion unlinks it from the page tree
/// instead of deleting the object, which is what makes `page_ref` usable by an undo. On a
/// document that already lists the page at that position this only restores the rotation.
pub fn restore_page(
    document: &mut Document,
    index: u32,
    page_ref: PageRef,
    before: RotationSnapshot,
) -> Result<(), AppError> {
    if index == 0 {
        return Err(AppError::Other("pages are numbered from 1".to_string()));
    }
    let page_id: ObjectId = page_ref.into();
    if document.get_object(page_id).is_err() {
        return Err(AppError::Other(format!(
            "page object {} {} no longer exists",
            page_ref.number, page_ref.generation
        )));
    }

    let current = document.get_pages();
    if let Some((&position, _)) = current.iter().find(|(_, id)| **id == page_id) {
        if position != index {
            unlink_page(document, page_id)?;
            insert_page_at(document, page_id, index)?;
        }
    } else {
        insert_page_at(document, page_id, index)?;
    }
    restore_rotation(document, page_id, before)
}

/// Removes a page from its parent's `/Kids` while keeping the page object itself (U-3).
///
/// `lopdf::Document::delete_pages` deletes the page object outright, which makes the page
/// reference in a delete result unusable: an undo could not put the page back. The page
/// dictionary and everything it references stay in the objects map; only the page tree stops
/// naming it.
fn unlink_page(document: &mut Document, page_id: ObjectId) -> Result<(), AppError> {
    let parent_id = page_parent(document, page_id)?;

    {
        let parent = document
            .get_dictionary_mut(parent_id)
            .map_err(|error| AppError::Other(format!("page tree unreadable: {error}")))?;
        let kids = parent
            .get_mut(b"Kids")
            .map_err(|error| AppError::Other(format!("page tree has no /Kids: {error}")))?
            .as_array_mut()
            .map_err(|error| AppError::Other(format!("page tree /Kids is unreadable: {error}")))?;
        let Some(position) = kids
            .iter()
            .position(|kid| kid.as_reference().ok() == Some(page_id))
        else {
            return Err(AppError::Other(
                "page is not in its parent's /Kids".to_string(),
            ));
        };
        kids.remove(position);
    }

    let mut node_id = Some(parent_id);
    while let Some(id) = node_id {
        let Some(node) = document
            .objects
            .get_mut(&id)
            .and_then(|object| object.as_dict_mut().ok())
        else {
            break;
        };
        if let Ok(count) = node.get(b"Count").and_then(Object::as_i64) {
            node.set(b"Count", Object::Integer((count - 1).max(0)));
        }
        node_id = node
            .get(b"Parent")
            .ok()
            .and_then(|object| object.as_reference().ok());
    }
    Ok(())
}

/// Inserts an existing page object into the page tree at a 1-based index.
fn insert_page_at(document: &mut Document, page_id: ObjectId, index: u32) -> Result<(), AppError> {
    let total = document.get_pages().len() as u32;
    if index > total + 1 {
        return Err(AppError::Other(format!(
            "page index {index} is out of range (document has {total} pages)"
        )));
    }

    // Find the neighbour the page goes before or after, so nested page trees keep their
    // structure instead of being flattened to the root.
    let (parent_id, offset) = if total == 0 {
        (root_pages_id(document)?, 0usize)
    } else if index <= total {
        let neighbour = *document
            .get_pages()
            .get(&index)
            .ok_or_else(|| AppError::Other(format!("page {index} is out of range")))?;
        let parent_id = page_parent(document, neighbour)?;
        let offset = kid_position(document, parent_id, neighbour)?;
        (parent_id, offset)
    } else {
        let last = *document
            .get_pages()
            .get(&total)
            .ok_or_else(|| AppError::Other("page tree is empty".to_string()))?;
        let parent_id = page_parent(document, last)?;
        let offset = kid_position(document, parent_id, last)? + 1;
        (parent_id, offset)
    };

    {
        let parent = document
            .get_dictionary_mut(parent_id)
            .map_err(|error| AppError::Other(format!("page tree unreadable: {error}")))?;
        let kids = parent
            .get_mut(b"Kids")
            .map_err(|error| AppError::Other(format!("page tree has no /Kids: {error}")))?
            .as_array_mut()
            .map_err(|error| AppError::Other(format!("page tree /Kids is unreadable: {error}")))?;
        kids.insert(offset.min(kids.len()), Object::Reference(page_id));
    }

    document
        .get_object_mut(page_id)
        .map_err(|error| AppError::Other(format!("page unreadable: {error}")))?
        .as_dict_mut()
        .map_err(|error| AppError::Other(format!("page is not a dictionary: {error}")))?
        .set(b"Parent", Object::Reference(parent_id));

    let mut node_id = Some(parent_id);
    while let Some(id) = node_id {
        let Some(node) = document
            .objects
            .get_mut(&id)
            .and_then(|object| object.as_dict_mut().ok())
        else {
            break;
        };
        if let Ok(count) = node.get(b"Count").and_then(Object::as_i64) {
            node.set(b"Count", Object::Integer(count + 1));
        }
        node_id = node
            .get(b"Parent")
            .ok()
            .and_then(|object| object.as_reference().ok());
    }
    Ok(())
}

fn page_parent(document: &Document, page_id: ObjectId) -> Result<ObjectId, AppError> {
    document
        .get_dictionary(page_id)
        .map_err(|error| AppError::Other(format!("page unreadable: {error}")))?
        .get(b"Parent")
        .ok()
        .and_then(|object| object.as_reference().ok())
        .ok_or_else(|| AppError::Other("page has no /Parent".to_string()))
}

fn kid_position(
    document: &Document,
    parent_id: ObjectId,
    child: ObjectId,
) -> Result<usize, AppError> {
    let parent = document
        .get_dictionary(parent_id)
        .map_err(|error| AppError::Other(format!("page tree unreadable: {error}")))?;
    let kids = parent
        .get(b"Kids")
        .ok()
        .and_then(|object| object.as_array().ok())
        .ok_or_else(|| AppError::Other("page tree has no /Kids".to_string()))?;
    kids.iter()
        .position(|kid| kid.as_reference().ok() == Some(child))
        .ok_or_else(|| AppError::Other("page is not in its parent's /Kids".to_string()))
}

/// Moves a page from one position to another, both 1-based.
pub fn move_page(document: &mut Document, from: u32, to: u32) -> Result<(), AppError> {
    let pages = document.get_pages();
    let total = pages.len() as u32;
    if from == 0 || from > total || to == 0 || to > total {
        return Err(AppError::Other(format!(
            "page move out of range: {from} -> {to} of {total}"
        )));
    }
    if from == to {
        return Ok(());
    }

    // Rebuild the /Kids array in the requested order. Reordering in place would
    // mean swapping references *and* updating /Parent links; rebuilding from the
    // final order keeps every page's parent correct by construction.
    let mut order: Vec<ObjectId> = pages.values().copied().collect();
    let moved = order.remove((from - 1) as usize);
    order.insert((to - 1) as usize, moved);

    let kids: Vec<Object> = order.iter().map(|id| Object::Reference(*id)).collect();
    let root_pages_id = root_pages_id(document)?;
    document
        .get_object_mut(root_pages_id)
        .map_err(|error| AppError::Other(format!("page tree unreadable: {error}")))?
        .as_dict_mut()
        .map_err(|error| AppError::Other(format!("page tree is not a dictionary: {error}")))?
        .set(b"Kids", Object::Array(kids));

    document.renumber_objects();
    Ok(())
}

/// Builds a new document from the selected pages, preserving their order.
pub fn extract_pages(source: &Document, pages: &[u32]) -> Result<Document, AppError> {
    if pages.is_empty() {
        return Err(AppError::Other(
            "no pages selected for extraction".to_string(),
        ));
    }

    let total = source.get_pages().len() as u32;
    for number in pages {
        if *number == 0 || *number > total {
            return Err(AppError::Other(format!(
                "page {number} is out of range (document has {total} pages)"
            )));
        }
    }

    let mut target = Document::with_version("1.4");
    let pages_id = target.new_object_id();

    let mut kids: Vec<Object> = Vec::with_capacity(pages.len());
    for number in pages {
        let page_id = copy_page_into(source, &mut target, *number, pages_id)?;
        kids.push(Object::Reference(page_id));
    }

    target.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => Object::Array(kids),
            "Count" => pages.len() as i64,
        }),
    );
    let catalog_id = target.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    target.trailer.set("Root", catalog_id);
    target.renumber_objects();

    Ok(target)
}

/// Splits a document into two at `at` (1-based): pages `1..at` and `at..end`.
pub fn split_at(document: &Document, at: u32) -> Result<(Document, Document), AppError> {
    let total = document.get_pages().len() as u32;
    if at == 0 || at > total {
        return Err(AppError::Other(format!(
            "split point {at} is out of range (document has {total} pages)"
        )));
    }
    if at == 1 || at > total {
        return Err(AppError::Other(format!(
            "split at {at} would leave an empty document"
        )));
    }

    let first: Vec<u32> = (1..at).collect();
    let second: Vec<u32> = (at..=total).collect();
    Ok((
        extract_pages(document, &first)?,
        extract_pages(document, &second)?,
    ))
}

/// Appends every page of `other` to `document`, returning the new page count.
pub fn merge(document: &mut Document, other: &Document) -> Result<usize, AppError> {
    let other_pages = other.get_pages();
    if other_pages.is_empty() {
        return Err(AppError::Other("nothing to merge".to_string()));
    }

    let root_pages_id = root_pages_id(document)?;
    let mut kids: Vec<Object> = document
        .get_object(root_pages_id)
        .and_then(|object| object.as_dict())
        .and_then(|pages| pages.get(b"Kids"))
        .and_then(Object::as_array)
        .cloned()
        .map_err(|error| AppError::Other(format!("page tree unreadable: {error}")))?;

    // Copy straight from `other` into `document`, parented to `document`'s own
    // page tree. An earlier draft staged through a third document, which left the
    // staged pages pointing at a /Pages node that was never inserted -- every
    // copied page had a dangling /Parent.
    for number in other_pages.keys() {
        let copied = copy_page_into(other, document, *number, root_pages_id)?;
        kids.push(Object::Reference(copied));
    }

    let count = kids.len() as i64;
    let pages = document
        .get_object_mut(root_pages_id)
        .map_err(|error| AppError::Other(format!("page tree unreadable: {error}")))?
        .as_dict_mut()
        .map_err(|error| AppError::Other(format!("page tree is not a dictionary: {error}")))?;
    pages.set(b"Kids", Object::Array(kids));
    pages.set(b"Count", Object::Integer(count));

    document.renumber_objects();
    Ok(count as usize)
}

/// Copies one page (and everything it references) from `source` into `target`.
///
/// A page's `/Contents` is a reference, and its `/Resources` may reference fonts
/// and XObjects; copying the page dictionary alone would leave those references
/// dangling in the target, producing a page that opens but renders blank.
fn copy_page_into(
    source: &Document,
    target: &mut Document,
    page_number: u32,
    parent_pages_id: ObjectId,
) -> Result<ObjectId, AppError> {
    let source_pages = source.get_pages();
    let source_page_id = *source_pages.get(&page_number).ok_or_else(|| {
        AppError::Other(format!("page {page_number} is not in the source document"))
    })?;

    let source_page = source
        .get_object(source_page_id)
        .map_err(|error| AppError::Other(format!("page unreadable: {error}")))?
        .as_dict()
        .map_err(|error| AppError::Other(format!("page is not a dictionary: {error}")))?
        .clone();

    let mut copied = Dictionary::new();
    for (key, value) in source_page.iter() {
        // /Parent must be repointed at the target's page tree; the source's
        // parent object does not exist here.
        if key == b"Parent" {
            continue;
        }
        copied.set(key.clone(), copy_value(source, target, value)?);
    }
    copied.set(b"Parent", Object::Reference(parent_pages_id));

    Ok(target.add_object(copied))
}

/// Deep-copies an object, remapping references into `target`.
fn copy_value(
    source: &Document,
    target: &mut Document,
    value: &Object,
) -> Result<Object, AppError> {
    Ok(match value {
        Object::Reference(id) => {
            let resolved = source
                .get_object(*id)
                .map_err(|error| AppError::Other(format!("dangling reference: {error}")))?
                .clone();
            let copied = copy_value(source, target, &resolved)?;
            Object::Reference(target.add_object(copied))
        }
        Object::Array(entries) => {
            let mut copied = Vec::with_capacity(entries.len());
            for entry in entries {
                copied.push(copy_value(source, target, entry)?);
            }
            Object::Array(copied)
        }
        Object::Dictionary(dictionary) => {
            let mut copied = Dictionary::new();
            for (key, entry) in dictionary.iter() {
                copied.set(key.clone(), copy_value(source, target, entry)?);
            }
            Object::Dictionary(copied)
        }
        Object::Stream(stream) => {
            let mut copied_dictionary = Dictionary::new();
            for (key, entry) in stream.dict.iter() {
                copied_dictionary.set(key.clone(), copy_value(source, target, entry)?);
            }
            Object::Stream(lopdf::Stream::new(
                copied_dictionary,
                stream.content.clone(),
            ))
        }
        other => other.clone(),
    })
}

/// Inserts `donor`'s pages into `document` at `before`, a 1-based page number.
///
/// `before` is the page that will end up *after* the inserted block, so `before == 1` puts the
/// donated pages at the front, and `before == count + 1` appends. The two boundary values are
/// inclusive on purpose: there is no way to express "insert after the last page" with a page
/// number otherwise, and `merge` would be the only option -- which is the same operation with a
/// fixed position.
///
/// Unlike [`merge`], the donor's pages are inserted rather than appended, so this is what the UI
/// calls **insert** and what **combine files** builds on when several donors are inserted in turn.
/// Returns the new total page count.
pub fn insert_pages(
    document: &mut Document,
    donor: &Document,
    before: u32,
) -> Result<usize, AppError> {
    let existing = document.get_pages();
    let total = existing.len() as u32;
    // `total + 1` is the append position and is legal; anything larger is not.
    if before == 0 || before > total + 1 {
        return Err(AppError::Other(format!(
            "cannot insert before page {before}: this document has {total} pages, so the \
             insertion point is 1..={}",
            total + 1
        )));
    }
    if donor.get_pages().is_empty() {
        return Err(AppError::Other(
            "the document being inserted has no pages".to_string(),
        ));
    }

    let root_pages_id = root_pages_id(document)?;
    let mut kids: Vec<Object> = document
        .get_object(root_pages_id)
        .and_then(|object| object.as_dict())
        .and_then(|pages| pages.get(b"Kids"))
        .and_then(Object::as_array)
        .cloned()
        .map_err(|error| AppError::Other(format!("page tree unreadable: {error}")))?;

    // The insertion index is the 0-based position of page `before`. Existing entries are only
    // reordered, never re-copied: they already point at this tree's `/Pages` node and their
    // objects are already in this document. Only donor pages go through `copy_page_into`, which
    // is what gives them a valid `/Parent` here.
    let insertion_index = (before - 1) as usize;
    let mut after: Vec<Object> = kids.split_off(insertion_index.min(kids.len()));

    let mut inserted = 0usize;
    for number in donor.get_pages().keys() {
        let copied = copy_page_into(donor, document, *number, root_pages_id)?;
        kids.push(Object::Reference(copied));
        inserted += 1;
    }
    kids.append(&mut after);

    let count = kids.len() as i64;
    let pages = document
        .get_object_mut(root_pages_id)
        .map_err(|error| AppError::Other(format!("page tree unreadable: {error}")))?
        .as_dict_mut()
        .map_err(|error| AppError::Other(format!("page tree is not a dictionary: {error}")))?;
    pages.set(b"Kids", Object::Array(kids));
    pages.set(b"Count", Object::Integer(count));

    document.renumber_objects();
    debug_assert!(inserted > 0, "a non-empty donor inserts at least one page");
    Ok(count as usize)
}

/// Sets each page's `/CropBox` to the given rectangle, in points.
///
/// `/CropBox` is a **view** property, like `/Rotate`: it changes what a viewer displays and prints
/// without touching the page's content stream, which is why this is a page-tree operation and not a
/// content rewrite. A crop does not delete anything -- the content outside the box is still in the
/// file and still extractable -- and that is stated in the UI rather than left to be discovered,
/// because "I cropped the confidential column out" is a false belief with real consequences.
///
/// The rectangle is normalised (corners may be given in any order) and clamped to each page's
/// effective media box: a crop box larger than the media box is not illegal in the specification,
/// but it renders as no crop at all in every viewer, so silently accepting it would produce a
/// "cropped" file that looks uncropped.
pub fn crop_pages(
    document: &mut Document,
    pages: &[u32],
    rect: (f32, f32, f32, f32),
) -> Result<usize, AppError> {
    if pages.is_empty() {
        return Err(AppError::Other(
            "no pages selected for cropping".to_string(),
        ));
    }
    let (x0, y0, x1, y1) = (
        rect.0.min(rect.2),
        rect.1.min(rect.3),
        rect.0.max(rect.2),
        rect.1.max(rect.3),
    );
    if (x1 - x0) <= 0.0 || (y1 - y0) <= 0.0 {
        return Err(AppError::Other(
            "the crop rectangle has no area".to_string(),
        ));
    }

    let page_ids = document.get_pages();
    let total = page_ids.len() as u32;
    for number in pages {
        if *number == 0 || *number > total {
            return Err(AppError::Other(format!(
                "page {number} is out of range (document has {total} pages)"
            )));
        }
    }

    let mut cropped = 0;
    let mut seen: Vec<u32> = Vec::with_capacity(pages.len());
    for number in pages {
        if seen.contains(number) {
            continue;
        }
        seen.push(*number);
        let page_id = *page_ids.get(number).expect("bounds checked above");
        let (mx0, my0, mx1, my1) = effective_media_box(document, page_id);
        // Clamp to the media box; a crop that escaped it would render as no crop at all.
        let box_ = [
            x0.max(mx0).min(mx1),
            y0.max(my0).min(my1),
            x1.max(mx0).min(mx1),
            y1.max(my0).min(my1),
        ];
        if box_[2] <= box_[0] || box_[3] <= box_[1] {
            return Err(AppError::Other(format!(
                "the crop rectangle does not overlap page {number}"
            )));
        }
        let page = document
            .get_object_mut(page_id)
            .map_err(|error| AppError::Other(format!("page unreadable: {error}")))?
            .as_dict_mut()
            .map_err(|error| AppError::Other(format!("page is not a dictionary: {error}")))?;
        page.set(
            b"CropBox",
            Object::Array(vec![
                box_[0].into(),
                box_[1].into(),
                box_[2].into(),
                box_[3].into(),
            ]),
        );
        cropped += 1;
    }

    Ok(cropped)
}

/// The page's effective `/MediaBox`, following inheritance from ancestors.
///
/// Inheritance matters: `/MediaBox` is inheritable, so a page in a tree whose root carries it has
/// no `/MediaBox` of its own, and reading only the page would report the US Letter fallback for a
/// document that is actually A4. Falls back to US Letter only when no ancestor declares one, which
/// is what the format requires a viewer to assume.
fn effective_media_box(document: &Document, page_id: ObjectId) -> (f32, f32, f32, f32) {
    const LETTER: (f32, f32, f32, f32) = (0.0, 0.0, 612.0, 792.0);
    let mut current = Some(page_id);
    let mut depth = 0;
    while let Some(id) = current {
        // A malformed /Parent cycle must not hang the app on a UI action.
        depth += 1;
        if depth > 64 {
            return LETTER;
        }
        let Ok(dict) = document.get_object(id).and_then(|o| o.as_dict()) else {
            return LETTER;
        };
        if let Some(rect) = box_from(dict.get(b"MediaBox").ok()) {
            return rect;
        }
        current = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    LETTER
}

/// Reads a four-number array into a normalised rectangle.
fn box_from(object: Option<&Object>) -> Option<(f32, f32, f32, f32)> {
    let array = object?.as_array().ok()?;
    if array.len() != 4 {
        return None;
    }
    let value = |index: usize| -> Option<f32> {
        array[index]
            .as_float()
            .ok()
            .or_else(|| array[index].as_i64().ok().map(|v| v as f32))
    };
    let (x0, y0, x1, y1) = (value(0)?, value(1)?, value(2)?, value(3)?);
    Some((x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)))
}

/// Where a page number is stamped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumberPosition {
    /// Centred in the bottom margin.
    BottomCentre,
    /// Centred in the top margin.
    TopCentre,
}

/// Stamps `first`..`first + n - 1` into the margin of each of `pages`, in one pass.
///
/// This is **not** a re-layout: the number is appended to the page's content stream as its own
/// text object, so the page's existing content is untouched and the stamp survives any viewer.
/// It is the same mechanism the watermark uses, deliberately -- a number that only exists in a
/// viewer's chrome is not a page number.
///
/// `first` allows a document to number from a value other than 1 (the "Bates-lite" part): a
/// deposition exhibit started at 1000 reads 1000, 1001, ...
///
/// The stamp is inset from the media box rather than the crop box, because a crop is a view
/// property and a number placed outside the crop would be invisible in the very mode the user is
/// about to print.
pub fn number_pages(
    document: &mut Document,
    pages: &[u32],
    first: u32,
    position: NumberPosition,
) -> Result<usize, AppError> {
    if pages.is_empty() {
        return Err(AppError::Other(
            "no pages selected for numbering".to_string(),
        ));
    }
    let page_ids = document.get_pages();
    let total = page_ids.len() as u32;
    for number in pages {
        if *number == 0 || *number > total {
            return Err(AppError::Other(format!(
                "page {number} is out of range (document has {total} pages)"
            )));
        }
    }

    let font_id = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    });

    let mut stamped = 0u32;
    for number in pages {
        let label = first + stamped;
        stamped += 1;
        let page_id = *page_ids.get(number).expect("bounds checked above");
        let (x0, y0, x1, y1) = effective_media_box(document, page_id);
        let width = x1 - x0;

        let text = label.to_string();
        let font_size = 10.0_f32;
        // Helvetica's mean advance, the same estimate the watermark uses. Exact widths would
        // mean parsing the font for a 10pt page number.
        let text_width = text.chars().count() as f32 * font_size * 0.5;
        let baseline = match position {
            NumberPosition::BottomCentre => y0 + 24.0,
            NumberPosition::TopCentre => y1 - 36.0,
        };
        let start_x = x0 + (width - text_width) / 2.0;

        let content = lopdf::content::Content {
            operations: vec![
                lopdf::content::Operation::new("q", vec![]),
                lopdf::content::Operation::new("BT", vec![]),
                lopdf::content::Operation::new(
                    "Tf",
                    vec![Object::Name(PAGE_NUMBER_FONT.to_vec()), font_size.into()],
                ),
                lopdf::content::Operation::new("Td", vec![start_x.into(), baseline.into()]),
                lopdf::content::Operation::new("Tj", vec![Object::string_literal(text)]),
                lopdf::content::Operation::new("ET", vec![]),
                lopdf::content::Operation::new("Q", vec![]),
            ],
        };
        let encoded = content
            .encode()
            .map_err(|error| AppError::Other(format!("could not encode content: {error}")))?;
        let stream_id = document.add_object(lopdf::Stream::new(dictionary! {}, encoded));

        append_content_stream(document, page_id, stream_id)?;

        let resources = crate::editor::textlocate::writable_resources_mut(document, page_id)?;
        let mut fonts = resources
            .get(b"Font")
            .ok()
            .and_then(|object| object.as_dict().ok())
            .cloned()
            .unwrap_or_default();
        fonts.set(PAGE_NUMBER_FONT, Object::Reference(font_id));
        resources.set(b"Font", Object::Dictionary(fonts));
    }

    Ok(stamped as usize)
}

/// The resource name a page number is installed under.
///
/// Not `F1`: a page's content almost always draws with `F1`, and taking that name over would
/// redraw the whole page in Helvetica. Same reasoning as the watermark's own font name.
const PAGE_NUMBER_FONT: &[u8] = b"PgNumF";

/// Appends `stream_id` to a page's `/Contents`, keeping an existing array intact.
fn append_content_stream(
    document: &mut Document,
    page_id: ObjectId,
    stream_id: ObjectId,
) -> Result<(), AppError> {
    let contents = document
        .get_object(page_id)
        .map_err(|error| AppError::Other(format!("page unreadable: {error}")))?
        .as_dict()
        .map_err(|error| AppError::Other(format!("page is not a dictionary: {error}")))?
        .get(b"Contents")
        .ok()
        .cloned();

    let mut array = match contents {
        Some(Object::Array(items)) => items,
        Some(Object::Reference(id)) => vec![Object::Reference(id)],
        // A page with no content is legal and gets its first stream here.
        _ => Vec::new(),
    };
    array.push(Object::Reference(stream_id));

    let page = document
        .get_object_mut(page_id)
        .map_err(|error| AppError::Other(format!("page unreadable: {error}")))?
        .as_dict_mut()
        .map_err(|error| AppError::Other(format!("page is not a dictionary: {error}")))?;
    page.set(b"Contents", Object::Array(array));
    Ok(())
}

/// Finds the root `/Pages` node via the catalog.
///
/// Walking the tree is not needed: the catalog's `/Pages` entry *is* the root,
/// and going through it means a document whose page tree is nested still gets
/// the correct node rather than the first `/Pages` encountered.
pub fn root_pages_id(document: &Document) -> Result<ObjectId, AppError> {
    let root = document
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|error| AppError::Other(format!("document has no /Root: {error}")))?;
    let catalog = document
        .get_object(root)
        .map_err(|error| AppError::Other(format!("catalog unreadable: {error}")))?
        .as_dict()
        .map_err(|error| AppError::Other(format!("catalog is not a dictionary: {error}")))?;
    catalog
        .get(b"Pages")
        .and_then(Object::as_reference)
        .map_err(|error| AppError::Other(format!("catalog has no /Pages: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::content::{Content, Operation};
    use lopdf::Stream;

    /// Builds an N-page document where each page's content stream contains its own
    /// number, so tests can prove a page kept its identity through a copy.
    fn multi_page_pdf(pages: u32) -> Document {
        let mut document = Document::with_version("1.4");
        let pages_id = document.new_object_id();
        let font_id = document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Courier",
        });
        let resources_id = document.add_object(dictionary! {
            "Font" => dictionary! { "F1" => font_id },
        });

        let mut kids = Vec::new();
        for number in 1..=pages {
            let content = Content {
                operations: vec![
                    Operation::new("BT", vec![]),
                    Operation::new("Tf", vec!["F1".into(), 24.into()]),
                    Operation::new("Td", vec![72.into(), 720.into()]),
                    Operation::new("Tj", vec![Object::string_literal(format!("page {number}"))]),
                    Operation::new("ET", vec![]),
                ],
            };
            let content_id =
                document.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
            let page_id = document.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Contents" => content_id,
                "Resources" => resources_id,
            });
            kids.push(Object::Reference(page_id));
        }

        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => Object::Array(kids),
                "Count" => pages as i64,
            }),
        );
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        document.trailer.set("Root", catalog_id);
        document.renumber_objects();
        document
    }

    fn page_count(document: &Document) -> usize {
        document.get_pages().len()
    }

    /// Builds a document whose pages carry the given labels, for donor/insert tests.
    fn labelled_pdf(labels: &[&str]) -> Document {
        let mut document = Document::with_version("1.4");
        let pages_id = document.new_object_id();
        let font_id = document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Courier",
        });
        let resources_id = document.add_object(dictionary! {
            "Font" => dictionary! { "F1" => font_id },
        });
        let mut kids = Vec::new();
        for label in labels {
            let content = Content {
                operations: vec![
                    Operation::new("BT", vec![]),
                    Operation::new("Tf", vec!["F1".into(), 24.into()]),
                    Operation::new("Td", vec![72.into(), 720.into()]),
                    Operation::new("Tj", vec![Object::string_literal(*label)]),
                    Operation::new("ET", vec![]),
                ],
            };
            let content_id =
                document.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
            let page_id = document.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Contents" => content_id,
                "Resources" => resources_id,
            });
            kids.push(Object::Reference(page_id));
        }
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => Object::Array(kids),
                "Count" => labels.len() as i64,
            }),
        );
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        document.trailer.set("Root", catalog_id);
        document
    }

    /// Every page's decoded content, in page order.
    fn page_texts(document: &Document) -> Vec<String> {
        document
            .get_pages()
            .values()
            .map(|id| String::from_utf8_lossy(&document.get_page_content(*id)).to_string())
            .collect()
    }

    /// Reads a page's first text-showing operator, i.e. its identity label.
    fn page_label(document: &Document, page_number: u32) -> String {
        let page_id = *document.get_pages().get(&page_number).unwrap();
        let content = document.get_page_content(page_id);
        let text = String::from_utf8_lossy(&content).to_string();
        let start = text.find("(page").expect("label present");
        let rest = &text[start + 1..];
        let end = rest.find(')').unwrap();
        rest[..end].to_string()
    }

    #[test]
    fn rotation_accumulates_and_wraps() {
        let mut document = multi_page_pdf(1);
        let page_id = *document.get_pages().get(&1).unwrap();

        assert_eq!(current_rotation(&document, page_id).unwrap(), 0);
        assert_eq!(rotate_page(&mut document, page_id, 90).unwrap(), 90);
        assert_eq!(rotate_page(&mut document, page_id, 90).unwrap(), 180);
        assert_eq!(rotate_page(&mut document, page_id, 270).unwrap(), 90);
        assert_eq!(rotate_page(&mut document, page_id, -90).unwrap(), 0);
    }

    #[test]
    fn an_inherited_rotation_is_read_through_the_page_tree() {
        let mut document = multi_page_pdf(1);
        let page_id = *document.get_pages().get(&1).unwrap();
        let root = document
            .trailer
            .get(b"Root")
            .unwrap()
            .as_reference()
            .unwrap();
        let pages_id = document
            .get_dictionary(root)
            .unwrap()
            .get(b"Pages")
            .unwrap()
            .as_reference()
            .unwrap();
        document
            .get_dictionary_mut(pages_id)
            .unwrap()
            .set(b"Rotate", Object::Integer(90));
        assert_eq!(
            current_rotation(&document, page_id).unwrap(),
            90,
            "an inherited /Rotate is what the viewer shows"
        );

        document
            .get_dictionary_mut(page_id)
            .unwrap()
            .set(b"Rotate", Object::Integer(180));
        assert_eq!(
            current_rotation(&document, page_id).unwrap(),
            180,
            "the page's own /Rotate overrides the inherited one"
        );

        // Rotating a page that inherits its rotation must add to what is displayed, not to 0.
        let mut inherited = multi_page_pdf(1);
        let inherited_page = *inherited.get_pages().get(&1).unwrap();
        let root = inherited
            .trailer
            .get(b"Root")
            .unwrap()
            .as_reference()
            .unwrap();
        let pages_id = inherited
            .get_dictionary(root)
            .unwrap()
            .get(b"Pages")
            .unwrap()
            .as_reference()
            .unwrap();
        inherited
            .get_dictionary_mut(pages_id)
            .unwrap()
            .set(b"Rotate", Object::Integer(270));
        assert_eq!(rotate_page(&mut inherited, inherited_page, 90).unwrap(), 0);
    }

    #[test]
    fn rotation_survives_a_save() {
        let mut document = multi_page_pdf(1);
        let page_id = *document.get_pages().get(&1).unwrap();
        rotate_page(&mut document, page_id, 90).unwrap();

        let mut buffer = Vec::new();
        document.save_to(&mut buffer).unwrap();
        let reloaded = Document::load_mem(&buffer).unwrap();
        let reloaded_page = *reloaded.get_pages().get(&1).unwrap();
        assert_eq!(current_rotation(&reloaded, reloaded_page).unwrap(), 90);
    }

    #[test]
    fn a_rotation_snapshot_restores_the_previous_angle_exactly() {
        let mut document = multi_page_pdf(1);
        let page_id = *document.get_pages().get(&1).unwrap();
        document
            .get_object_mut(page_id)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set(b"Rotate", Object::Integer(180));

        let before = rotation_snapshot(&document, page_id).unwrap();
        assert_eq!(
            before,
            RotationSnapshot {
                rotation: 180,
                explicit: true,
            }
        );
        assert_eq!(rotate_page(&mut document, page_id, 90).unwrap(), 270);

        restore_rotation(&mut document, page_id, before).unwrap();
        assert_eq!(current_rotation(&document, page_id).unwrap(), 180);
        assert_eq!(
            document
                .get_dictionary(page_id)
                .unwrap()
                .get(b"Rotate")
                .unwrap()
                .as_i64()
                .unwrap(),
            180,
            "an explicit prior angle must be restored as the page's own /Rotate"
        );
    }

    #[test]
    fn restoring_an_inherited_rotation_removes_the_pages_explicit_angle() {
        let mut document = multi_page_pdf(1);
        let page_id = *document.get_pages().get(&1).unwrap();
        let pages_id = root_pages_id(&document).unwrap();
        document
            .get_dictionary_mut(pages_id)
            .unwrap()
            .set(b"Rotate", Object::Integer(270));

        let before = rotation_snapshot(&document, page_id).unwrap();
        assert_eq!(
            before,
            RotationSnapshot {
                rotation: 270,
                explicit: false,
            }
        );
        assert_eq!(rotate_page(&mut document, page_id, 90).unwrap(), 0);
        assert!(
            document
                .get_dictionary(page_id)
                .unwrap()
                .get(b"Rotate")
                .is_ok(),
            "precondition: the turn itself writes an explicit /Rotate on the page"
        );

        restore_rotation(&mut document, page_id, before).unwrap();
        assert_eq!(current_rotation(&document, page_id).unwrap(), 270);
        assert!(
            document
                .get_dictionary(page_id)
                .unwrap()
                .get(b"Rotate")
                .is_err(),
            "restoring an inherited angle must remove the page's explicit /Rotate rather than \
             write the inherited value onto the page"
        );
    }

    #[test]
    fn a_deleted_page_restores_at_its_index_with_its_rotation() {
        let mut document = multi_page_pdf(4);
        let page2 = *document.get_pages().get(&2).unwrap();
        document
            .get_object_mut(page2)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set(b"Rotate", Object::Integer(180));

        let removed = delete_pages_recording(&mut document, &[2]).unwrap();
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].index, 2);
        assert_eq!(
            removed[0].rotation,
            RotationSnapshot {
                rotation: 180,
                explicit: true,
            }
        );
        assert_eq!(removed[0].page_ref, PageRef::from(page2));
        assert_eq!(page_count(&document), 3);
        assert_eq!(page_label(&document, 2), "page 3");
        // Something touched the orphaned page object while it was out of the tree; the
        // snapshot, not the object's current dict, is what the restore must put back.
        document
            .get_object_mut(page2)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set(b"Rotate", Object::Integer(0));

        restore_page(
            &mut document,
            removed[0].index,
            removed[0].page_ref,
            removed[0].rotation,
        )
        .unwrap();

        assert_eq!(page_count(&document), 4);
        assert_eq!(page_label(&document, 1), "page 1");
        assert_eq!(page_label(&document, 2), "page 2");
        assert_eq!(page_label(&document, 3), "page 3");
        assert_eq!(page_label(&document, 4), "page 4");
        let restored = *document.get_pages().get(&2).unwrap();
        assert_eq!(
            restored, page2,
            "the page must be the object that was removed"
        );
        assert_eq!(current_rotation(&document, restored).unwrap(), 180);
    }

    #[test]
    fn restoring_a_deleted_page_preserves_an_inherited_rotation() {
        let mut document = multi_page_pdf(3);
        let pages_id = root_pages_id(&document).unwrap();
        document
            .get_dictionary_mut(pages_id)
            .unwrap()
            .set(b"Rotate", Object::Integer(90));
        let page2 = *document.get_pages().get(&2).unwrap();
        let before = rotation_snapshot(&document, page2).unwrap();
        assert_eq!(
            before,
            RotationSnapshot {
                rotation: 90,
                explicit: false,
            }
        );

        let removed = delete_pages_recording(&mut document, &[2]).unwrap();
        // The orphaned page acquired an explicit angle while it was out of the tree; restoring
        // an inherited snapshot must remove it so the ancestor's 90 applies again.
        document
            .get_object_mut(page2)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set(b"Rotate", Object::Integer(0));
        restore_page(
            &mut document,
            removed[0].index,
            removed[0].page_ref,
            removed[0].rotation,
        )
        .unwrap();

        let restored = *document.get_pages().get(&2).unwrap();
        assert_eq!(current_rotation(&document, restored).unwrap(), 90);
        assert!(
            document
                .get_dictionary(restored)
                .unwrap()
                .get(b"Rotate")
                .is_err(),
            "the restored page must still inherit its angle rather than claim its own"
        );
    }

    #[test]
    fn rejects_a_non_quarter_turn() {
        let mut document = multi_page_pdf(1);
        let page_id = *document.get_pages().get(&1).unwrap();
        let error = rotate_page(&mut document, page_id, 45).unwrap_err();
        assert!(error.to_string().contains("multiple of 90"));
    }

    #[test]
    fn delete_removes_the_named_pages_only() {
        let mut document = multi_page_pdf(5);
        // Delete pages 2 and 4: their labels are the proof of identity.
        delete_pages(&mut document, &[2, 4]).unwrap();

        assert_eq!(page_count(&document), 3);
        assert_eq!(page_label(&document, 1), "page 1");
        assert_eq!(page_label(&document, 2), "page 3");
        assert_eq!(page_label(&document, 3), "page 5");
    }

    #[test]
    fn delete_handles_descending_renumbering() {
        // Deleting {1, 2} naively in ascending order would delete page 1, then the
        // page that used to be 3. Both labels must be gone, and page 3 must remain.
        let mut document = multi_page_pdf(4);
        delete_pages(&mut document, &[1, 2]).unwrap();

        assert_eq!(page_count(&document), 2);
        assert_eq!(page_label(&document, 1), "page 3");
        assert_eq!(page_label(&document, 2), "page 4");
    }

    #[test]
    fn delete_rejects_removing_every_page() {
        // A PDF with zero pages is invalid; refusing beats writing a broken file.
        let mut document = multi_page_pdf(2);
        let error = delete_pages(&mut document, &[1, 2]).unwrap_err();
        assert!(error.to_string().contains("every page"));
    }

    #[test]
    fn delete_rejects_out_of_range_pages() {
        let mut document = multi_page_pdf(2);
        let error = delete_pages(&mut document, &[3]).unwrap_err();
        assert!(error.to_string().contains("out of range"));
        // Nothing should have been deleted by a rejected request.
        assert_eq!(page_count(&document), 2);
    }

    #[test]
    fn move_reorders_pages() {
        let mut document = multi_page_pdf(4);
        move_page(&mut document, 1, 3).unwrap();

        assert_eq!(page_label(&document, 1), "page 2");
        assert_eq!(page_label(&document, 2), "page 3");
        assert_eq!(page_label(&document, 3), "page 1");
        assert_eq!(page_label(&document, 4), "page 4");
    }

    #[test]
    fn move_rejects_out_of_range() {
        let mut document = multi_page_pdf(3);
        assert!(move_page(&mut document, 0, 1).is_err());
        assert!(move_page(&mut document, 1, 9).is_err());
    }

    #[test]
    fn extract_keeps_the_requested_pages_and_their_content() {
        let source = multi_page_pdf(5);
        let extracted = extract_pages(&source, &[4, 2]).unwrap();

        assert_eq!(page_count(&extracted), 2);
        // Requested order is preserved, not source order.
        assert_eq!(page_label(&extracted, 1), "page 4");
        assert_eq!(page_label(&extracted, 2), "page 2");
    }

    #[test]
    fn extracted_document_is_self_contained() {
        // If /Contents were copied shallowly, reloading would fail or the page
        // would render blank. Round-tripping proves the object graph came along.
        let source = multi_page_pdf(3);
        let mut extracted = extract_pages(&source, &[2]).unwrap();

        let mut buffer = Vec::new();
        extracted.save_to(&mut buffer).unwrap();
        let reloaded = Document::load_mem(&buffer).unwrap();
        assert_eq!(page_count(&reloaded), 1);
        assert_eq!(page_label(&reloaded, 1), "page 2");
    }

    #[test]
    fn extract_rejects_an_empty_selection() {
        let source = multi_page_pdf(2);
        assert!(extract_pages(&source, &[]).is_err());
    }

    #[test]
    fn split_produces_two_documents_covering_every_page() {
        let source = multi_page_pdf(5);
        let (first, second) = split_at(&source, 3).unwrap();

        assert_eq!(page_count(&first), 2);
        assert_eq!(page_count(&second), 3);
        assert_eq!(page_label(&first, 1), "page 1");
        assert_eq!(page_label(&first, 2), "page 2");
        assert_eq!(page_label(&second, 1), "page 3");
        assert_eq!(page_label(&second, 3), "page 5");
    }

    #[test]
    fn split_rejects_a_point_that_would_empty_a_document() {
        let source = multi_page_pdf(3);
        assert!(split_at(&source, 1).is_err());
        assert!(split_at(&source, 4).is_err());
        assert!(split_at(&source, 0).is_err());
    }

    #[test]
    fn merge_appends_every_page_of_the_second_document() {
        let mut first = multi_page_pdf(2);
        let second = multi_page_pdf(3);
        let total = merge(&mut first, &second).unwrap();

        assert_eq!(total, 5);
        assert_eq!(page_count(&first), 5);
        assert_eq!(page_label(&first, 1), "page 1");
        assert_eq!(page_label(&first, 3), "page 1"); // second document's first page
        assert_eq!(page_label(&first, 5), "page 3");
    }

    #[test]
    fn merged_document_is_self_contained() {
        let mut first = multi_page_pdf(1);
        let second = multi_page_pdf(2);
        merge(&mut first, &second).unwrap();

        let mut buffer = Vec::new();
        first.save_to(&mut buffer).unwrap();
        let reloaded = Document::load_mem(&buffer).unwrap();
        assert_eq!(page_count(&reloaded), 3);
        assert_eq!(page_label(&reloaded, 3), "page 2");
    }

    #[test]
    fn merge_rejects_an_empty_source() {
        let mut first = multi_page_pdf(1);
        let empty = Document::with_version("1.4");
        assert!(merge(&mut first, &empty).is_err());
    }

    #[test]
    fn root_pages_id_reports_a_catalog_less_document() {
        let document = Document::with_version("1.4");
        assert!(root_pages_id(&document).is_err());
    }

    /// The text drawn on one page, as the raw decoded content stream.
    fn text_at(document: &Document, page_number: u32) -> String {
        let page_id = *document
            .get_pages()
            .get(&page_number)
            .unwrap_or_else(|| panic!("no page {page_number}"));
        String::from_utf8_lossy(&document.get_page_content(page_id)).to_string()
    }

    #[test]
    fn insert_places_the_donor_before_the_named_page() {
        let mut document = multi_page_pdf(3);
        let donor = labelled_pdf(&["donor A", "donor B"]);
        let total = insert_pages(&mut document, &donor, 2).unwrap();

        assert_eq!(total, 5);
        assert!(text_at(&document, 1).contains("page 1"));
        assert!(text_at(&document, 2).contains("donor A"));
        assert!(text_at(&document, 3).contains("donor B"));
        assert!(text_at(&document, 4).contains("page 2"));
        assert!(text_at(&document, 5).contains("page 3"));
    }

    #[test]
    fn insert_at_one_prepends_and_at_count_plus_one_appends() {
        let donor = labelled_pdf(&["INSERTED"]);
        let mut front = multi_page_pdf(2);
        insert_pages(&mut front, &donor, 1).unwrap();
        assert!(text_at(&front, 1).contains("INSERTED"));
        assert!(text_at(&front, 2).contains("page 1"));

        let mut back = multi_page_pdf(2);
        insert_pages(&mut back, &donor, 3).unwrap();
        assert!(text_at(&back, 2).contains("page 2"));
        assert!(text_at(&back, 3).contains("INSERTED"));
    }

    #[test]
    fn insert_rejects_a_point_past_the_end() {
        let mut document = multi_page_pdf(2);
        let donor = labelled_pdf(&["donor"]);
        // 3 is legal (append); 4 is not.
        let error = insert_pages(&mut document, &donor, 4).unwrap_err();
        assert!(error.to_string().contains("insertion point"));
        assert_eq!(page_count(&document), 2);
    }

    #[test]
    fn inserted_pages_keep_their_content_after_a_save() {
        // A shallow copy would leave the donor page's /Contents pointing at an object that is
        // not in this document, so the page would survive in memory and break here.
        let mut document = multi_page_pdf(1);
        let donor = labelled_pdf(&["from the donor"]);
        insert_pages(&mut document, &donor, 1).unwrap();

        let mut buffer = Vec::new();
        document.save_to(&mut buffer).unwrap();
        let reloaded = Document::load_mem(&buffer).unwrap();
        assert!(text_at(&reloaded, 1).contains("from the donor"));
        assert!(text_at(&reloaded, 2).contains("page 1"));
    }

    #[test]
    fn crop_sets_a_view_box_without_touching_content() {
        let mut document = multi_page_pdf(1);
        let before = {
            let page_id = *document.get_pages().get(&1).unwrap();
            document.get_page_content(page_id)
        };

        let cropped = crop_pages(&mut document, &[1], (10.0, 20.0, 300.0, 400.0)).unwrap();
        assert_eq!(cropped, 1);

        let page_id = *document.get_pages().get(&1).unwrap();
        let page = document.get_object(page_id).unwrap().as_dict().unwrap();
        let box_ = page.get(b"CropBox").unwrap().as_array().unwrap();
        let value = |i: usize| box_[i].as_float().unwrap();
        assert_eq!(
            (value(0), value(1), value(2), value(3)),
            (10.0, 20.0, 300.0, 400.0)
        );
        // The claim the UI makes: a crop hides, it does not delete.
        assert_eq!(document.get_page_content(page_id), before);
    }

    #[test]
    fn crop_normalises_a_reversed_rectangle() {
        let mut document = multi_page_pdf(1);
        crop_pages(&mut document, &[1], (300.0, 400.0, 10.0, 20.0)).unwrap();
        let page_id = *document.get_pages().get(&1).unwrap();
        let page = document.get_object(page_id).unwrap().as_dict().unwrap();
        let box_ = page.get(b"CropBox").unwrap().as_array().unwrap();
        // Corners given swapped still produce a positive-area box.
        assert!(box_[2].as_float().unwrap() > box_[0].as_float().unwrap());
        assert!(box_[3].as_float().unwrap() > box_[1].as_float().unwrap());
    }

    #[test]
    fn crop_clamps_to_the_media_box() {
        // The fixture is 595 x 842. A box that ran past it would render as no crop at all.
        let mut document = multi_page_pdf(1);
        crop_pages(&mut document, &[1], (0.0, 0.0, 5000.0, 5000.0)).unwrap();
        let page_id = *document.get_pages().get(&1).unwrap();
        let page = document.get_object(page_id).unwrap().as_dict().unwrap();
        let box_ = page.get(b"CropBox").unwrap().as_array().unwrap();
        assert_eq!(box_[2].as_float().unwrap(), 595.0);
        assert_eq!(box_[3].as_float().unwrap(), 842.0);
    }

    #[test]
    fn crop_rejects_an_empty_rectangle() {
        let mut document = multi_page_pdf(1);
        assert!(crop_pages(&mut document, &[1], (10.0, 10.0, 10.0, 40.0)).is_err());
        assert!(crop_pages(&mut document, &[], (0.0, 0.0, 10.0, 10.0)).is_err());
    }

    #[test]
    fn numbering_stamps_sequential_labels_from_the_first_value() {
        let mut document = multi_page_pdf(3);
        let stamped = number_pages(
            &mut document,
            &[1, 2, 3],
            1000,
            NumberPosition::BottomCentre,
        )
        .unwrap();
        assert_eq!(stamped, 3);

        let texts = page_texts(&document);
        assert!(texts[0].contains("page 1") && texts[0].contains("(1000)"));
        assert!(texts[1].contains("(1001)"));
        assert!(texts[2].contains("(1002)"));
    }

    #[test]
    fn numbering_only_stamps_the_selected_pages() {
        let mut document = multi_page_pdf(3);
        number_pages(&mut document, &[2], 7, NumberPosition::TopCentre).unwrap();

        let texts = page_texts(&document);
        assert!(!texts[0].contains("(7)"));
        assert!(texts[1].contains("(7)"));
        assert!(!texts[2].contains("(7)"));
        // A number stamped onto one page must not renumber the rest.
        assert!(texts[2].contains("page 3"));
    }

    #[test]
    fn numbering_does_not_take_over_the_pages_own_font_name() {
        // The fixture draws with /F1. Installing the number's font under that name would
        // redraw the page in Helvetica -- the defect WATERMARK_FONT's comment warns about.
        let mut document = multi_page_pdf(1);
        number_pages(&mut document, &[1], 1, NumberPosition::BottomCentre).unwrap();

        let page_id = *document.get_pages().get(&1).unwrap();
        let page = document.get_object(page_id).unwrap().as_dict().unwrap();
        let resources = page
            .get(b"Resources")
            .unwrap()
            .as_dict()
            .or_else(|_| {
                // The write path may leave /Resources an indirect object; resolve it either way.
                let id = page.get(b"Resources").unwrap().as_reference().unwrap();
                document.get_object(id).unwrap().as_dict()
            })
            .unwrap();
        let fonts = resources.get(b"Font").unwrap().as_dict().unwrap();
        assert!(fonts.has(b"F1"), "the page's own F1 must survive");
        assert!(fonts.has(PAGE_NUMBER_FONT));
        let original = fonts.get(b"F1").unwrap().as_reference().unwrap();
        let ours = fonts.get(PAGE_NUMBER_FONT).unwrap().as_reference().unwrap();
        assert_ne!(original, ours, "F1 must not be repointed at our font");
    }

    #[test]
    fn numbering_survives_a_save() {
        let mut document = multi_page_pdf(1);
        number_pages(&mut document, &[1], 42, NumberPosition::BottomCentre).unwrap();

        let mut buffer = Vec::new();
        document.save_to(&mut buffer).unwrap();
        let reloaded = Document::load_mem(&buffer).unwrap();
        let page_id = *reloaded.get_pages().get(&1).unwrap();
        let content = String::from_utf8_lossy(&reloaded.get_page_content(page_id)).to_string();
        assert!(content.contains("(42)"));
        // The page's own text is still there: numbering appends, it does not replace.
        assert!(content.contains("page 1"));
    }

    #[test]
    fn numbering_rejects_out_of_range_and_empty_selections() {
        let mut document = multi_page_pdf(1);
        assert!(number_pages(&mut document, &[2], 1, NumberPosition::BottomCentre).is_err());
        assert!(number_pages(&mut document, &[], 1, NumberPosition::BottomCentre).is_err());
    }

    #[test]
    fn split_then_merge_round_trips_page_count() {
        let source = multi_page_pdf(4);
        let (mut first, second) = split_at(&source, 2).unwrap();
        let total = merge(&mut first, &second).unwrap();
        assert_eq!(total, 4);
        assert_eq!(page_label(&first, 1), "page 1");
        assert_eq!(page_label(&first, 4), "page 4");
    }
}
