//! Reading and writing AcroForm field values (P3.3, design D-F1..D-F7).
//!
//! # Why this module exists at all
//!
//! PDFium is the reader and the renderer, and it fills text fields correctly. It does **not** fill
//! buttons: `set_checked()` on a checkbox returns `Ok` and changes nothing (§1.2 of the design,
//! measured). A fill surface that called it would show the user a tick, save, and produce a file
//! that still shows an empty box — a false success, which I-F1 forbids.
//!
//! So the *read* and *write* halves of a fill both go through the document's own dictionaries here,
//! and PDFium is not in this path. That is D-F1: PDFium discovers, this module mutates.
//!
//! # What "read" means, and why it is not the PDFium field
//!
//! D-F3 says a button's state names come from `/AP`. `pdfium-render 0.8.37` cannot supply them:
//! its only `/AP` accessor is `FPDFAnnot_GetAP`, which returns the *selected* appearance stream
//! rather than the key set under `/AP /N`. The names are therefore read from the same lopdf
//! document the write lands in — which is stricter than D-F3 asked for, because a name cannot then
//! differ between what was read and what was written.
//!
//! # Preservation (D-F4)
//!
//! Every mutation here is an **incremental update**: the source bytes are kept verbatim as the
//! first revision and one more revision is appended. Nothing before the append point is rewritten,
//! so "everything we did not write is preserved byte for byte" is a property of the mechanism
//! rather than a promise the writer has to keep carefully. `a_fill_preserves_the_source_bytes_verbatim_as_its_first_revision`
//! asserts it on the actual bytes: the output must start with the input.
//!
//! The alternative — load, mutate, re-serialise — would rewrite every object in the file. That
//! passes a test that compares rendered output and destroys signatures, object streams, and any
//! vendor extension a producer emitted in an order we would not reproduce.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, IncrementalDocument, Object, ObjectId, Stream};

use crate::editor::barcode::{self, Symbology};
use crate::model::AppError;

/// One field in the document's form, as this build understands it.
///
/// `states` is empty for a text field and carries the **on** states for a button, in the order the
/// document lists them. `Off` is deliberately absent from `states`: it is the one state every
/// button has (ISO 32000-1 12.7.4.2.3) and offering it as a "choice" the user picks from a list of
/// *values* would present "off" as a value the field can be filled *with*.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormField {
    /// The fully qualified name (parent names joined with `.`), which is what a caller writes to.
    pub name: String,
    /// The field's `/FT` as the document spells it: `Tx`, `Btn`, `Ch`, `Sig`, or anything else.
    pub field_type: String,
    /// `/Ff`, raw. The UI reads individual bits; this module exposes the number so a flag this
    /// build does not model is still visible to a caller that does.
    pub flags: i64,
    /// The current `/V` as text, or `None` when the document carries no `/V`.
    ///
    /// A name object (`/Yes`) is rendered without its slash, so a caller comparing against
    /// [`states`](Self::states) compares like with like.
    pub value: Option<String>,
    /// The on-states of a button, from `/AP /N` of every widget in the field. Empty otherwise.
    pub states: Vec<String>,
    /// `/Opt` of a choice field, as text. Empty otherwise.
    pub options: Vec<String>,
    /// `/I` of a choice field: the zero-based selected indices. Empty otherwise.
    pub selected_indices: Vec<i64>,
    /// Widget rectangles in PDF points, `[x0, y0, x1, y1]`, one per widget. The UI places its
    /// input controls from these.
    pub rects: Vec<[f32; 4]>,
    /// `/Ff` bit 1. A read-only field is listed (the user must see it) but cannot be filled.
    pub read_only: bool,
    /// `/Ff` bit 17 for a button — the field is a radio group rather than a set of checkboxes.
    pub radio: bool,
    /// For a barcode field written by this build, the symbology: `"qr"` or `"pdf417"`.
    ///
    /// Read from `/DocuProBarcode`; absent on every other field. A barcode field is a read-only
    /// push button (`/FT /Btn`, `/Ff` bits 1 and 17) whose `/AP /N` draws the symbol, so it is
    /// listed and carries the data it encodes in `/V` without being fillable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub barcode: Option<String>,
    /// The zero-based page each entry of [`rects`](Self::rects) sits on, in the same order.
    ///
    /// `None` for a rect whose page could not be resolved. This is not an error: `/P` is optional in
    /// ISO 32000-1 and a widget need not be reachable from any page's `/Annots`. The UI must not draw
    /// an unresolved rect on page 0 — an input box over unrelated content is worse than an absent one
    /// — so the absence is carried through rather than guessed (design §10.1).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rect_pages: Vec<Option<u32>>,
}

impl FormField {
    /// Whether this build can write a value into this field.
    ///
    /// `Sig` is excluded because a signature is not a fill; `Tx`, `Btn` and `Ch` are the three
    /// the design covers. A type outside them is still *listed* so the UI can show it as
    /// present-but-unsupported rather than silently omitting a field the user can see in another
    /// viewer.
    pub fn is_fillable(&self) -> bool {
        !self.read_only && matches!(self.field_type.as_str(), "Tx" | "Btn" | "Ch")
    }
}

/// Everything this module needs to know about one field's dictionary, resolved.
///
/// Held separately from [`FormField`] because the *write* needs the object ids and the parent
/// chain, and those are not part of the public shape the frontend sees.
struct FieldLocations {
    /// The field dictionary that carries `/FT`/`/V` — the parent for a radio group, else the
    /// widget itself.
    field_id: ObjectId,
    /// Every widget dictionary of the field, which is where `/AS` must be written.
    widget_ids: Vec<ObjectId>,
}

/// A form whose fields were read successfully, plus where each one lives.
pub struct OpenForm {
    source_bytes: Vec<u8>,
    /// Where the bytes came from, when they came from a file. `enforceable_level` reads `/DocMDP`
    /// through PDFium as a fallback when the catalog's own `/Perms` entry is absent, and that fallback
    /// needs a path. `None` for [`open_bytes`], where the bytes are the whole story.
    source_path: Option<PathBuf>,
    fields: Vec<FormField>,
    locations: BTreeMap<String, FieldLocations>,
}

impl std::fmt::Debug for OpenForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenForm")
            .field("fields", &self.fields)
            .field("source_len", &self.source_bytes.len())
            .finish_non_exhaustive()
    }
}

impl OpenForm {
    /// The fields, in the order the document's `/Fields` array lists them.
    pub fn fields(&self) -> &[FormField] {
        &self.fields
    }

    /// One field by fully qualified name.
    pub fn field(&self, name: &str) -> Option<&FormField> {
        self.fields.iter().find(|field| field.name == name)
    }
}

/// Reads the document at `path` and enumerates its form fields.
///
/// Refuses an XFA form by name (D-F6): an XFA document's values live in the XML packet, so filling
/// the `/AcroForm` half would produce a file that other viewers show unchanged. An encrypted
/// document is refused by the caller's read-only guard, not here — this function's job is forms.
pub fn open(path: &Path) -> Result<OpenForm, AppError> {
    let bytes = std::fs::read(path)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
    let mut form = open_bytes(bytes)?;
    form.source_path = Some(path.to_path_buf());
    Ok(form)
}

/// [`open`] over bytes already in memory.
pub fn open_bytes(source_bytes: Vec<u8>) -> Result<OpenForm, AppError> {
    let document = Document::load_mem(&source_bytes)
        .map_err(|error| AppError::Other(format!("could not open PDF: {error}")))?;

    if has_xfa(&document)? {
        return Err(AppError::XfaFormUnsupported);
    }

    let mut fields = Vec::new();
    let mut locations = BTreeMap::new();
    collect_fields(&document, None, &mut fields, &mut locations)?;

    // D5 (ruled 2026-11-15): a document with nothing to fill is refused by name rather than opened
    // as an empty form. Reported against a real LEA Berlin government form — Excel 2016 producer, no
    // `/AcroForm`, zero widgets — where the surface opened and did nothing, which reads as a broken
    // app instead of as a document with no form. Inventing a field here is forbidden (D-F3/I-F2), so
    // the honest answer is a refusal that says why.
    //
    // This is the only gate on emptiness. An all-read-only form is *not* refused here: D-F7 lists
    // those fields so the user can see them, and refuses the write instead. Refusing to open would
    // hide the very fields the refusal is about.
    if fields.is_empty() {
        return Err(AppError::NoFillableFormFields);
    }

    Ok(OpenForm {
        source_bytes,
        source_path: None,
        fields,
        locations,
    })
}

/// One object, with an indirect reference followed to the object it names.
///
/// ISO 32000-1 lets *any* value be indirect, and producers use that freedom: reportlab writes
/// `/Rect` and `/T` through references, and an appearance dictionary is routinely `/AP 5 0 R`.
/// A lookup that reads the reference and stops sees `Object::Reference` where it expects a
/// dictionary, an array or a name. Every such miss is silent — an empty `states` makes a
/// checkbox untickable rather than raising — so the dereference has to be part of the lookup.
fn resolve<'a>(document: &'a Document, object: &'a Object) -> Option<&'a Object> {
    match object {
        Object::Reference(id) => document.get_object(*id).ok(),
        other => Some(other),
    }
}

/// `dictionary[key]`, following an indirect reference. `None` when absent or unresolvable.
fn get_resolved<'a>(
    document: &'a Document,
    dictionary: &'a lopdf::Dictionary,
    key: &[u8],
) -> Option<&'a Object> {
    dictionary
        .get(key)
        .ok()
        .and_then(|object| resolve(document, object))
}

/// Whether the catalog's `/AcroForm` carries `/XFA`.
///
/// `/XFA` may be an array of alternating name/stream pairs rather than a single stream, so its
/// presence is what matters and its shape does not: either spelling means the form is dynamic.
fn has_xfa(document: &Document) -> Result<bool, AppError> {
    let Some(form) = document
        .catalog()
        .ok()
        .and_then(|catalog| catalog.get(b"AcroForm").ok())
        .and_then(|form| match form {
            Object::Reference(id) => document.get_object(*id).ok(),
            other => Some(other),
        })
        .and_then(|form| form.as_dict().ok())
    else {
        return Ok(false);
    };
    Ok(form.has(b"XFA"))
}

/// Walks `/AcroForm /Fields`, descending through `/Kids` and joining names with `.`.
///
/// `inherited` carries the parent's `/T` segments so a kid's qualified name is built without a
/// second pass, and also which `/FT` applies: a field's type may sit on an ancestor (ISO 32000-1
/// 12.7.3.1), which is how a radio group's `/FT /Btn` reaches its widgets.
fn collect_fields(
    document: &Document,
    inherited: Option<Inherited>,
    fields: &mut Vec<FormField>,
    locations: &mut BTreeMap<String, FieldLocations>,
) -> Result<(), AppError> {
    let start = match inherited {
        None => {
            let catalog = document
                .catalog()
                .map_err(|error| AppError::Other(format!("this PDF has no catalog: {error}")))?;
            let form = catalog
                .get(b"AcroForm")
                .ok()
                .and_then(|form| match form {
                    Object::Reference(id) => document.get_object(*id).ok(),
                    other => Some(other),
                })
                .and_then(|form| form.as_dict().ok());
            let Some(form) = form else {
                // No `/AcroForm` at all: this walk contributes nothing and stops. It is the caller
                // ([`open_bytes`]) that turns an empty result into a named refusal (D5), so that the
                // decision lives in one place rather than at every early return in this recursion.
                return Ok(());
            };
            match form.get(b"Fields").and_then(Object::as_array) {
                Ok(entries) => entries.clone(),
                Err(_) => return Ok(()),
            }
        }
        Some(ref inherited) => inherited.children.clone(),
    };

    for entry in start {
        let Object::Reference(id) = entry else {
            continue;
        };
        let Some(dictionary) = document.get_object(id).ok().and_then(|o| o.as_dict().ok()) else {
            continue;
        };

        let carries_type_here = dictionary.has(b"FT");
        let inherited = Inherited {
            name: inherited
                .as_ref()
                .map(|parent| parent.name.clone())
                .unwrap_or_default(),
            field_type: get_resolved(document, dictionary, b"FT")
                .and_then(|ft| ft.as_name().ok())
                .map(|ft| String::from_utf8_lossy(ft).to_string())
                .or_else(|| {
                    inherited
                        .as_ref()
                        .and_then(|parent| parent.field_type.clone())
                }),
            flags: get_resolved(document, dictionary, b"Ff")
                .and_then(|ff| ff.as_i64().ok())
                .or_else(|| inherited.as_ref().and_then(|parent| parent.flags)),
            children: Vec::new(),
            field_id: if carries_type_here {
                Some(id)
            } else {
                inherited.as_ref().and_then(|parent| parent.field_id)
            },
            value: get_resolved(document, dictionary, b"V")
                .and_then(object_text)
                .or_else(|| inherited.as_ref().and_then(|parent| parent.value.clone())),
        };

        // The qualified name: a segment with no `/T` contributes nothing, which is how a widget
        // kid of a named parent ends up with the parent's name rather than an empty segment.
        let mut name = inherited.name.clone();
        if let Some(title) = get_resolved(document, dictionary, b"T").and_then(|t| t.as_str().ok())
        {
            let segment = decode_text_string(title);
            if !segment.is_empty() {
                if !name.is_empty() {
                    name.push('.');
                }
                name.push_str(&segment);
            }
        }

        let kids: Vec<Object> = get_resolved(document, dictionary, b"Kids")
            .and_then(|kids| kids.as_array().ok())
            .cloned()
            .unwrap_or_default();

        // Whether this dictionary is itself a widget: an annotation with a `/Subtype` and a
        // `/Rect`. A field may be merged with its single widget (the common case), in which case
        // it is both the field and the widget and there is nothing to descend into.
        let is_widget = get_resolved(document, dictionary, b"Subtype")
            .and_then(|subtype| subtype.as_name().ok())
            .map(|subtype| subtype == b"Widget")
            .unwrap_or(false)
            || get_resolved(document, dictionary, b"Rect").is_some();

        if !kids.is_empty() {
            // Descend. `Kids` may mix widgets (radio group kids) with real sub-fields (a
            // hierarchical name), and only the recursion can tell them apart.
            let child_inherited = Inherited {
                name: name.clone(),
                field_type: inherited.field_type.clone(),
                flags: inherited.flags,
                children: kids,
                field_id: inherited.field_id,
                value: inherited.value.clone(),
            };
            let before = fields.len();
            collect_fields(document, Some(child_inherited), fields, locations)?;
            if fields.len() == before && !name.is_empty() {
                // A parent whose kids produced nothing is itself a field with no widget this
                // build can place; listing it would put a nameless box in the UI.
                continue;
            }
            continue;
        }

        if name.is_empty() {
            continue;
        }

        let field = describe_field(document, id, &name, &inherited, is_widget);
        let widget_ids = if is_widget { vec![id] } else { Vec::new() };

        // A field is identified by its fully qualified name, so two dictionaries carrying the same
        // name are the same field. This is not a tidiness rule: a radio group's parent holds `/FT`,
        // `/Ff` and `/V` while each kid holds one option's `/AP /N`, so the recursion reaches the
        // option names through dictionaries that all inherit the parent's name. Pushing them as
        // separate fields lists the group once per kid and shows exactly one option -- the bug the
        // radio test caught.
        //
        // `field_id` stays the dictionary that carries `/FT`, because that is where `/V` is
        // written; the widgets are where `/AS` goes, and there are several of those.
        let locations_entry = locations
            .entry(name.clone())
            .or_insert_with(|| FieldLocations {
                field_id: inherited.field_id.unwrap_or(id),
                widget_ids: Vec::new(),
            });
        let field_id = locations_entry.field_id;
        for widget in widget_ids {
            if !locations_entry.widget_ids.contains(&widget) {
                locations_entry.widget_ids.push(widget);
            }
        }

        match fields.iter_mut().find(|existing| existing.name == name) {
            Some(existing) => merge_field(existing, field),
            None => fields.push(field),
        }

        // `/V` is written to the dictionary that carries `/FT`. A radio group's kids inherit `/FT`
        // from their parent and carry only `/AP`, so the parent's id must win even though the kids
        // were reached later; taking the first id that *has* `/FT` is the rule that gets both
        // cases right, because a kid never has one.
        let carries_type = document
            .get_object(id)
            .ok()
            .and_then(|object| object.as_dict().ok())
            .map(|dictionary| dictionary.has(b"FT"))
            .unwrap_or(false);
        let previous_carries_type = document
            .get_object(field_id)
            .ok()
            .and_then(|object| object.as_dict().ok())
            .map(|dictionary| dictionary.has(b"FT"))
            .unwrap_or(false);
        if carries_type && !previous_carries_type {
            if let Some(entry) = locations.get_mut(&name) {
                entry.field_id = id;
            }
        }
    }

    Ok(())
}

/// What a child inherits from its ancestors while [`collect_fields`] descends.
struct Inherited {
    name: String,
    field_type: Option<String>,
    flags: Option<i64>,
    children: Vec<Object>,
    /// The ancestor that carries `/FT`, if any. A radio group's parent is that dictionary and
    /// `/V` belongs on it; the kids are widgets with no `/FT` of their own.
    field_id: Option<ObjectId>,
    /// The value an ancestor carries, so a radio group's `/V` on its parent is visible through
    /// the kid widgets the read walks.
    value: Option<String>,
}

/// Folds a second view of the same field into the first.
///
/// Two dictionaries share a name only when they are parts of one field (a parent and its widgets),
/// so every disagreement here is a *layer*, not a conflict: the parent's `/V` and the kid's states
/// are both wanted, and neither replaces the other. States and rects accumulate; the layer reached
/// first already carries `/V`, which is why it is kept when both have one.
fn merge_field(into: &mut FormField, from: FormField) {
    for state in from.states {
        if !into.states.contains(&state) {
            into.states.push(state);
        }
    }
    // `rect_pages` is parallel to `rects`, so a rect that survives the dedup must carry its page
    // with it. Zipping rather than merging the two lists separately is what keeps them aligned: a
    // page list that drifted out of step would place a widget on another widget's page.
    for (index, rect) in from.rects.into_iter().enumerate() {
        if !into.rects.contains(&rect) {
            into.rects.push(rect);
            into.rect_pages
                .push(from.rect_pages.get(index).copied().flatten());
        }
    }
    for option in from.options {
        if !into.options.contains(&option) {
            into.options.push(option);
        }
    }
    if into.value.is_none() {
        into.value = from.value;
    }
    if into.selected_indices.is_empty() {
        into.selected_indices = from.selected_indices;
    }
    into.read_only |= from.read_only;
    into.radio |= from.radio;
    if into.barcode.is_none() {
        into.barcode = from.barcode;
    }
    if into.field_type == "unknown" {
        into.field_type = from.field_type;
    }
    into.flags |= from.flags;
}

/// Builds the public [`FormField`] for one dictionary.
fn describe_field(
    document: &Document,
    id: ObjectId,
    name: &str,
    inherited: &Inherited,
    is_widget: bool,
) -> FormField {
    let dictionary = document
        .get_object(id)
        .ok()
        .and_then(|object| object.as_dict().ok());

    let field_type = inherited
        .field_type
        .clone()
        .unwrap_or_else(|| "unknown".to_string());
    let flags = inherited.flags.unwrap_or(0);

    let value = dictionary
        .and_then(|dictionary| get_resolved(document, dictionary, b"V"))
        .and_then(object_text)
        .or_else(|| inherited.value.clone());

    let mut states = Vec::new();
    let mut rects = Vec::new();
    let mut rect_pages = Vec::new();
    if field_type == "Btn" {
        // Read the on-states from `/AP /N`, of every widget in the field.
        let widgets: Vec<ObjectId> = if is_widget {
            vec![id]
        } else {
            dictionary
                .and_then(|dictionary| get_resolved(document, dictionary, b"Kids"))
                .and_then(|kids| kids.as_array().ok())
                .map(|kids| {
                    kids.iter()
                        .filter_map(|kid| kid.as_reference().ok())
                        .collect()
                })
                .unwrap_or_default()
        };
        for widget in widgets {
            let Some(widget_dict) = document
                .get_object(widget)
                .ok()
                .and_then(|object| object.as_dict().ok())
            else {
                continue;
            };
            if let Some(rect) = get_resolved(document, widget_dict, b"Rect").and_then(rect_of) {
                rects.push(rect);
                rect_pages.push(page_of_widget(document, widget));
            }
            for state in appearance_states(document, widget_dict) {
                if state != "Off" && !states.contains(&state) {
                    states.push(state);
                }
            }
        }
    } else if is_widget {
        if let Some(rect) = dictionary
            .and_then(|dictionary| get_resolved(document, dictionary, b"Rect"))
            .and_then(rect_of)
        {
            rects.push(rect);
            rect_pages.push(page_of_widget(document, id));
        }
    }

    let options: Vec<String> = dictionary
        .and_then(|dictionary| get_resolved(document, dictionary, b"Opt"))
        .and_then(|opt| opt.as_array().ok())
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| match entry {
                    // `/Opt` entries may be `(text)` or an array of `[export value, display text]`;
                    // the display text is what a user picks from.
                    Object::Array(pair) => pair.last().and_then(object_text),
                    other => object_text(other),
                })
                .collect()
        })
        .unwrap_or_default();

    let selected_indices: Vec<i64> = dictionary
        .and_then(|dictionary| get_resolved(document, dictionary, b"I"))
        .and_then(|indices| indices.as_array().ok())
        .map(|indices| {
            indices
                .iter()
                .filter_map(|index| index.as_i64().ok())
                .collect()
        })
        .unwrap_or_default();

    let barcode = dictionary
        .and_then(|dictionary| get_resolved(document, dictionary, b"DocuProBarcode"))
        .and_then(|marker| marker.as_name().ok())
        .map(|marker| String::from_utf8_lossy(marker).to_string());

    FormField {
        name: name.to_string(),
        field_type,
        flags,
        value,
        states,
        options,
        selected_indices,
        rects,
        rect_pages,
        read_only: flags & 1 != 0,
        radio: flags & 32768 != 0,
        barcode,
    }
}

/// The zero-based page a widget sits on, or `None` when the document does not say (design §10.1).
///
/// Two routes, and either can be the only one a given producer gives us:
///
/// 1. `/P` — the direct statement. Both committed form fixtures carry it, but it is optional in
///    ISO 32000-1, so its absence is a shape to handle rather than a broken file.
/// 2. The page's `/Annots` — the containment relation. A widget listed in a page's `/Annots` is on
///    that page by definition, which makes this the authority when `/P` is missing.
///
/// `/P` is checked first because it needs no page walk. `None` is returned rather than a default:
/// a rect drawn on the wrong page puts an input box over unrelated content, so an unresolved page is
/// carried to the caller instead of being guessed onto page 0.
fn page_of_widget(document: &Document, widget_id: ObjectId) -> Option<u32> {
    if let Some(page_id) = document
        .get_object(widget_id)
        .ok()
        .and_then(|object| object.as_dict().ok())
        .and_then(|dictionary| get_resolved(document, dictionary, b"P"))
        .and_then(|page| page.as_reference().ok())
    {
        // `get_pages()` is keyed 1-based, which is the PDF page label; the UI counts from zero.
        return document
            .get_pages()
            .iter()
            .find(|(_, id)| **id == page_id)
            .map(|(number, _)| number.saturating_sub(1));
    }

    document
        .get_pages()
        .iter()
        .find(|(_, page_id)| {
            document
                .get_object(**page_id)
                .ok()
                .and_then(|object| object.as_dict().ok())
                .and_then(|page| get_resolved(document, page, b"Annots"))
                .and_then(|annots| annots.as_array().ok())
                .map(|annots| {
                    annots
                        .iter()
                        .any(|entry| entry.as_reference().ok() == Some(widget_id))
                })
                .unwrap_or(false)
        })
        .map(|(number, _)| number.saturating_sub(1))
}

/// The on-state key names under `/AP /N`.
///
/// `/N` is either a single stream (one appearance, no states — a text field or a push button) or a
/// dictionary whose keys are the state names. Only the dictionary form has states, so a stream
/// yields none, which is the honest answer: a push button has no value to write.
///
/// Both `/AP` and `/N` are resolved through references. `/AP 5 0 R` and `/AP<</N 6 0 R>>` are
/// ordinary producer output, and reading either as an opaque `Object::Reference` yields no states —
/// which the UI turns into a disabled control, not an error (D9).
fn appearance_states(document: &Document, widget: &lopdf::Dictionary) -> Vec<String> {
    let Some(normal) = get_resolved(document, widget, b"AP")
        .and_then(|ap| ap.as_dict().ok())
        .and_then(|ap| get_resolved(document, ap, b"N"))
    else {
        return Vec::new();
    };
    match normal {
        // A single stream: no states to enumerate. A push button has no value to write.
        Object::Dictionary(states) => states
            .iter()
            .map(|(key, _)| String::from_utf8_lossy(key).to_string())
            .collect(),
        _ => Vec::new(),
    }
}

/// A `/Rect` as `[x0, y0, x1, y1]` in points, normalised so `x0 <= x1` and `y0 <= y1`.
///
/// A rectangle is allowed to be written either way round, and a producer that writes it
/// top-to-bottom produces a rect whose components look negative to anyone who assumes order. The
/// UI draws an outline from these, so normalising here is cheaper than in every consumer.
fn rect_of(object: &Object) -> Option<[f32; 4]> {
    let values = object.as_array().ok()?;
    if values.len() != 4 {
        return None;
    }
    let mut numbers = [0.0f32; 4];
    for (slot, value) in numbers.iter_mut().zip(values) {
        *slot = value.as_float().ok()?;
    }
    Some([
        numbers[0].min(numbers[2]),
        numbers[1].min(numbers[3]),
        numbers[0].max(numbers[2]),
        numbers[1].max(numbers[3]),
    ])
}

/// The text of a string or name object.
///
/// A name loses its leading slash because `/V /Yes` and `/V (Yes)` are the same claim about the
/// field's value, and a caller comparing against [`FormField::states`] must not have to know which
/// spelling the producer chose.
fn object_text(object: &Object) -> Option<String> {
    match object {
        Object::String(bytes, _) => Some(decode_text_string(bytes)),
        Object::Name(bytes) => Some(String::from_utf8_lossy(bytes).to_string()),
        _ => None,
    }
}

/// Decodes a PDF text string, honouring the UTF-16BE BOM that a producer uses for non-ASCII.
///
/// ISO 32000-1 7.9.2: a string is PDFDocEncoding unless it starts with `FE FF`, which makes it
/// big-endian UTF-16. Returning the raw bytes for the non-BOM case is deliberate — PDFDocEncoding
/// agrees with Latin-1 in the ASCII range, which is every field name this build writes, and
/// guessing further would invent characters for bytes we cannot map.
pub(crate) fn decode_text_string(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).to_string()
    }
}

/// A field the Prepare Form surface asks this build to create (P3.12.2, P3.12.3).
///
/// `field_type` is one of `text`, `checkbox`, `radio`, `list`, `dropdown`, `signature`,
/// `barcode-qr` or `barcode-pdf417`. `page` is zero-based, matching [`FormField::rect_pages`].
/// `options` is required for `radio`, `list` and `dropdown` and ignored otherwise. `data` is the
/// payload a barcode field encodes and is required for the two barcode types.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewField {
    pub name: String,
    pub field_type: String,
    pub page: u32,
    pub rect: [f32; 4],
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub data: String,
}

/// The result of one successful field creation.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateOutcome {
    /// Where the copy carrying the new field was written.
    pub path: String,
    /// How many fields were created.
    pub created: usize,
}

/// The field shape, validated before any object is built.
enum FieldShape {
    Text,
    Checkbox,
    Radio,
    List,
    Dropdown,
    Signature,
    BarcodeQr,
    BarcodePdf417,
}

impl FieldShape {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "text" => Some(FieldShape::Text),
            "checkbox" => Some(FieldShape::Checkbox),
            "radio" => Some(FieldShape::Radio),
            "list" => Some(FieldShape::List),
            "dropdown" => Some(FieldShape::Dropdown),
            "signature" => Some(FieldShape::Signature),
            "barcode-qr" => Some(FieldShape::BarcodeQr),
            "barcode-pdf417" => Some(FieldShape::BarcodePdf417),
            _ => None,
        }
    }

    fn field_type(&self) -> &'static str {
        match self {
            FieldShape::Text => "Tx",
            FieldShape::Checkbox
            | FieldShape::Radio
            | FieldShape::BarcodeQr
            | FieldShape::BarcodePdf417 => "Btn",
            FieldShape::List | FieldShape::Dropdown => "Ch",
            FieldShape::Signature => "Sig",
        }
    }

    fn barcode(&self) -> Option<Symbology> {
        match self {
            FieldShape::BarcodeQr => Some(Symbology::Qr),
            FieldShape::BarcodePdf417 => Some(Symbology::Pdf417),
            _ => None,
        }
    }
}

/// Builds the `/AP /N` appearance stream for a field box or button.
///
/// `mark` draws a check inside the box; otherwise the stream is an empty white box with a border.
/// The box is in the widget's own space (its `/BBox` starts at the origin), matching the appearance
/// discipline the annotation writer uses.
fn field_appearance(width: f32, height: f32, mark: bool) -> Stream {
    let mut operations = vec![
        Operation::new("q", vec![]),
        Operation::new("rg", vec![1.into(), 1.into(), 1.into()]),
        Operation::new(
            "re",
            vec![
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(width),
                Object::Real(height),
            ],
        ),
        Operation::new("f", vec![]),
        Operation::new(
            "RG",
            vec![Object::Real(0.0), Object::Real(0.0), Object::Real(0.0)],
        ),
        Operation::new("w", vec![Object::Real(1.0)]),
        Operation::new(
            "re",
            vec![
                Object::Real(0.5),
                Object::Real(0.5),
                Object::Real((width - 1.0).max(0.0)),
                Object::Real((height - 1.0).max(0.0)),
            ],
        ),
        Operation::new("S", vec![]),
    ];
    if mark {
        let x0 = width * 0.22;
        let y0 = height * 0.5;
        let x1 = width * 0.45;
        let y1 = height * 0.2;
        let x2 = width * 0.8;
        let y2 = height * 0.8;
        operations.push(Operation::new("w", vec![Object::Real(2.0)]));
        operations.push(Operation::new(
            "m",
            vec![Object::Real(x0), Object::Real(y0)],
        ));
        operations.push(Operation::new(
            "l",
            vec![Object::Real(x1), Object::Real(y1)],
        ));
        operations.push(Operation::new(
            "l",
            vec![Object::Real(x2), Object::Real(y2)],
        ));
        operations.push(Operation::new("S", vec![]));
    }
    operations.push(Operation::new("Q", vec![]));

    let content = Content { operations };
    let mut stream = Stream::new(
        lopdf::Dictionary::new(),
        content.encode().unwrap_or_default(),
    );
    stream.dict.set("Type", Object::Name(b"XObject".to_vec()));
    stream.dict.set("Subtype", Object::Name(b"Form".to_vec()));
    stream.dict.set(
        "BBox",
        Object::Array(vec![
            Object::Real(0.0),
            Object::Real(0.0),
            Object::Real(width),
            Object::Real(height),
        ]),
    );
    stream
}

/// Encodes a text string for a PDF dictionary, using UTF-16BE with a BOM when it is not ASCII.
fn pdf_text_object(text: &str) -> Object {
    if text.is_ascii() {
        Object::string_literal(text.as_bytes())
    } else {
        let mut bytes = vec![0xFE, 0xFF];
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_be_bytes());
        }
        Object::String(bytes, lopdf::StringFormat::Literal)
    }
}

fn normalised_rect(rect: [f32; 4]) -> Result<[f32; 4], AppError> {
    if !rect.iter().all(|value| value.is_finite()) {
        return Err(AppError::Other(
            "the field rectangle must contain finite numbers".to_string(),
        ));
    }
    let normalised = [
        rect[0].min(rect[2]),
        rect[1].min(rect[3]),
        rect[0].max(rect[2]),
        rect[1].max(rect[3]),
    ];
    let width = normalised[2] - normalised[0];
    let height = normalised[3] - normalised[1];
    if width < 1.0 || height < 1.0 {
        return Err(AppError::Other(
            "the field rectangle is too small to place a widget".to_string(),
        ));
    }
    Ok(normalised)
}

fn validate_new_field(field: &NewField) -> Result<FieldShape, AppError> {
    if field.name.trim().is_empty() {
        return Err(AppError::Other("the field needs a name".to_string()));
    }
    let shape = FieldShape::parse(&field.field_type).ok_or_else(|| {
        AppError::Other(format!(
            "the field type \"{}\" is not one this build can create",
            field.field_type
        ))
    })?;
    let rect = normalised_rect(field.rect)?;

    if let Some(symbology) = shape.barcode() {
        barcode::encode(symbology, &field.data)?;
    }

    let needs_options = matches!(
        shape,
        FieldShape::Radio | FieldShape::List | FieldShape::Dropdown
    );
    if needs_options {
        let minimum = if matches!(shape, FieldShape::Radio) {
            2
        } else {
            1
        };
        if field.options.len() < minimum {
            return Err(AppError::Other(format!(
                "a {} field needs at least {} option(s)",
                field.field_type, minimum
            )));
        }
        let mut seen = std::collections::BTreeSet::new();
        for option in &field.options {
            if option.trim().is_empty() {
                return Err(AppError::Other(
                    "a field option cannot be empty".to_string(),
                ));
            }
            if matches!(shape, FieldShape::Radio) && option == "Off" {
                return Err(AppError::Other(
                    "a radio option cannot be named \"Off\"".to_string(),
                ));
            }
            if !seen.insert(option.clone()) {
                return Err(AppError::Other(format!(
                    "the option \"{option}\" is listed more than once"
                )));
            }
        }
        if matches!(shape, FieldShape::Radio) {
            let per_option = (rect[3] - rect[1]) / field.options.len() as f32;
            if per_option < 4.0 {
                return Err(AppError::Other(
                    "the rectangle is too short for one radio option per row".to_string(),
                ));
            }
        }
    }
    Ok(shape)
}

/// Creates `field` as a real AcroForm field and writes an incrementally-appended copy at `target`.
///
/// The edited-copy discipline is the same one `fill_to` uses: the source bytes stay verbatim as
/// the first revision, every new object is appended, and the saved bytes are re-read before the
/// call succeeds. The original file is never touched.
pub fn create_field_to<F>(
    source: &Path,
    target: &Path,
    field: &NewField,
    exists: F,
) -> Result<CreateOutcome, AppError>
where
    F: Fn(&Path) -> bool,
{
    create_fields_to(source, target, std::slice::from_ref(field), exists)
}

/// Creates one or more fields in a **single** sibling copy (hand test 2026-12-27, Q4 option a).
///
/// Each field is appended as its own incremental revision of the same bytes, so the copy the user
/// keeps holds every field at once — not one copy per field. The certification check runs once
/// against the source, as for a single field.
pub fn create_fields_to<F>(
    source: &Path,
    target: &Path,
    fields: &[NewField],
    exists: F,
) -> Result<CreateOutcome, AppError>
where
    F: Fn(&Path) -> bool,
{
    if fields.is_empty() {
        return Err(AppError::Other("no fields to create".to_string()));
    }
    let source_bytes = std::fs::read(source)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;

    let level = crate::editor::signature::verify::enforceable_level(&source_bytes, source);
    crate::editor::signature::editpolicy::check(
        level,
        crate::editor::signature::editpolicy::EditKind::FormFill,
    )?;

    let mut bytes = source_bytes;
    for field in fields {
        bytes = append_field(&bytes, field)?;
        verify_created(&bytes, field)?;
    }

    let final_path = if exists(target) {
        crate::editor::save::next_edited_path(target, exists)?
    } else {
        target.to_path_buf()
    };
    crate::editor::save::write_atomically(&final_path, &bytes)?;
    Ok(CreateOutcome {
        path: final_path.to_string_lossy().to_string(),
        created: fields.len(),
    })
}

fn verify_created(bytes: &[u8], field: &NewField) -> Result<(), AppError> {
    let form = open_bytes(bytes.to_vec())?;
    let Some(created) = form.field(&field.name) else {
        return Err(AppError::Other(format!(
            "the field \"{}\" was not present after saving",
            field.name
        )));
    };
    let shape = validate_new_field(field)?;
    let expected_type = shape.field_type();
    if created.field_type != expected_type {
        return Err(AppError::Other(format!(
            "the saved field type is /{}, expected /{expected_type}",
            created.field_type
        )));
    }
    if field.required && created.flags & 2 == 0 {
        return Err(AppError::Other(
            "the required flag did not persist on the saved field".to_string(),
        ));
    }
    if let Some(symbology) = shape.barcode() {
        if created.barcode.as_deref() != Some(symbology.marker()) {
            return Err(AppError::Other(
                "the barcode marker did not persist on the saved field".to_string(),
            ));
        }
        if created.value.as_deref() != Some(field.data.as_str()) {
            return Err(AppError::Other(
                "the barcode data did not persist on the saved field".to_string(),
            ));
        }
        if !created.read_only {
            return Err(AppError::Other(
                "a barcode field must stay read-only after saving".to_string(),
            ));
        }
    }
    if matches!(shape, FieldShape::Radio) {
        if !created.radio {
            return Err(AppError::Other(
                "the radio flag did not persist on the saved field".to_string(),
            ));
        }
        if created.states != field.options {
            return Err(AppError::Other(
                "the radio states did not persist on the saved field".to_string(),
            ));
        }
        if created.rects.len() != field.options.len() {
            return Err(AppError::Other(
                "the radio widgets did not all persist".to_string(),
            ));
        }
    } else {
        let expected = normalised_rect(field.rect)?;
        if !created.rects.contains(&expected) {
            return Err(AppError::Other(
                "the saved field's rectangle does not match the request".to_string(),
            ));
        }
    }
    if matches!(shape, FieldShape::List | FieldShape::Dropdown) && created.options != field.options
    {
        return Err(AppError::Other(
            "the saved field's options do not match the request".to_string(),
        ));
    }
    Ok(())
}

fn append_field(source_bytes: &[u8], field: &NewField) -> Result<Vec<u8>, AppError> {
    let shape = validate_new_field(field)?;
    let rect = normalised_rect(field.rect)?;
    let previous = Document::load_mem(source_bytes)
        .map_err(|error| AppError::Other(format!("could not open PDF: {error}")))?;
    if has_xfa(&previous)? {
        return Err(AppError::XfaFormUnsupported);
    }

    let mut existing_fields = Vec::new();
    let mut existing_locations = BTreeMap::new();
    collect_fields(
        &previous,
        None,
        &mut existing_fields,
        &mut existing_locations,
    )?;
    if existing_fields
        .iter()
        .any(|existing| existing.name == field.name)
    {
        return Err(AppError::Other(format!(
            "a field named \"{}\" already exists in this document",
            field.name
        )));
    }

    let page_id = previous
        .get_pages()
        .get(&(field.page + 1))
        .copied()
        .ok_or_else(|| {
            AppError::Other(format!(
                "page {} does not exist in this document",
                field.page + 1
            ))
        })?;
    let catalog_id = previous
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|_| AppError::Other("this document has no catalog".to_string()))?;

    let existing_form: Option<(Option<ObjectId>, lopdf::Dictionary)> = previous
        .catalog()
        .ok()
        .and_then(|catalog| catalog.get(b"AcroForm").ok())
        .and_then(|value| match value {
            Object::Reference(id) => previous
                .get_object(*id)
                .ok()
                .and_then(|object| object.as_dict().ok())
                .cloned()
                .map(|form| (Some(*id), form)),
            other => other.as_dict().ok().cloned().map(|form| (None, form)),
        });
    let existing_entries: Vec<Object> = existing_form
        .as_ref()
        .map(|(_, form)| match form.get(b"Fields") {
            Ok(Object::Reference(id)) => previous
                .get_object(*id)
                .ok()
                .and_then(|object| object.as_array().ok())
                .cloned()
                .unwrap_or_default(),
            Ok(Object::Array(entries)) => entries.clone(),
            _ => Vec::new(),
        })
        .unwrap_or_default();

    let mut incremental = IncrementalDocument::create_from(source_bytes.to_vec(), previous);

    let (field_ref, mut annot_refs) = match &shape {
        FieldShape::Radio => {
            build_radio_group(&mut incremental, field, &rect, page_id, shape.field_type())?
        }
        other => {
            let id = build_single_field(&mut incremental, field, &rect, page_id, other)?;
            (Object::Reference(id), vec![Object::Reference(id)])
        }
    };
    // The visible field label (hand test 2026-12-27, Q3 option a): the field name printed just
    // above its box.
    let label_id = build_field_label(&mut incremental, field, &rect, page_id)?;
    annot_refs.push(Object::Reference(label_id));

    // Stage the page and append the widget(s) to its /Annots.
    incremental
        .opt_clone_object_to_new_document(page_id)
        .map_err(|error| AppError::Other(format!("could not stage the page: {error}")))?;
    let existing_annots = incremental
        .new_document
        .get_object(page_id)
        .ok()
        .and_then(|object| object.as_dict().ok())
        .and_then(|page| page.get(b"Annots").ok().cloned());
    match existing_annots {
        Some(Object::Array(mut entries)) => {
            entries.extend(annot_refs.clone());
            incremental
                .new_document
                .get_object_mut(page_id)
                .and_then(Object::as_dict_mut)
                .map_err(|_| AppError::Other("the page is not a dictionary".to_string()))?
                .set("Annots", Object::Array(entries));
        }
        Some(Object::Reference(annots_id)) => {
            incremental
                .opt_clone_object_to_new_document(annots_id)
                .map_err(|error| AppError::Other(format!("could not stage /Annots: {error}")))?;
            incremental
                .new_document
                .get_object_mut(annots_id)
                .and_then(Object::as_array_mut)
                .map_err(|_| AppError::Other("/Annots is not an array".to_string()))?
                .extend(annot_refs);
        }
        _ => {
            incremental
                .new_document
                .get_object_mut(page_id)
                .and_then(Object::as_dict_mut)
                .map_err(|_| AppError::Other("the page is not a dictionary".to_string()))?
                .set("Annots", Object::Array(annot_refs));
        }
    }

    // Stage the catalog and extend (or create) the /AcroForm.
    incremental
        .opt_clone_object_to_new_document(catalog_id)
        .map_err(|error| AppError::Other(format!("could not stage the catalog: {error}")))?;
    let mut form_dictionary = existing_form
        .as_ref()
        .map(|(_, form)| form.clone())
        .unwrap_or_default();
    let mut fields = existing_entries;
    fields.push(field_ref);
    form_dictionary.set("Fields", Object::Array(fields));
    form_dictionary.set("NeedAppearances", Object::Boolean(true));
    if !form_dictionary.has(b"DA") {
        form_dictionary.set("DA", Object::string_literal(b"/Helv 12 Tf 0 g".to_vec()));
    }
    let mut resources = form_dictionary
        .get(b"DR")
        .ok()
        .and_then(|value| value.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    let mut fonts = resources
        .get(b"Font")
        .ok()
        .and_then(|value| value.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    if !fonts.has(b"Helv") {
        let font_id = incremental.new_document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        fonts.set("Helv", Object::Reference(font_id));
        resources.set("Font", Object::Dictionary(fonts));
        form_dictionary.set("DR", Object::Dictionary(resources));
    }

    match existing_form.as_ref().and_then(|(id, _)| *id) {
        Some(form_id) => {
            incremental
                .opt_clone_object_to_new_document(form_id)
                .map_err(|error| AppError::Other(format!("could not stage /AcroForm: {error}")))?;
            incremental
                .new_document
                .set_object(form_id, Object::Dictionary(form_dictionary));
        }
        None => {
            let catalog = incremental
                .new_document
                .get_object_mut(catalog_id)
                .and_then(Object::as_dict_mut)
                .map_err(|_| AppError::Other("the catalog is not a dictionary".to_string()))?;
            catalog.set("AcroForm", Object::Dictionary(form_dictionary));
        }
    }

    let mut bytes = Vec::new();
    incremental.save_to(&mut bytes).map_err(|error| {
        AppError::Other(format!("could not append the form-field revision: {error}"))
    })?;
    Ok(bytes)
}

/// Draws the field's name as a visible label just above the field box.
///
/// A FreeText annotation with its own `/AP` appearance and no `/FT`, so it is not a form field
/// and never appears in `/AcroForm /Fields`; the page raster composites it because PDFium
/// renders annotations. The label uses the field's own name (hand test 2026-12-27, Q3 option a).
fn build_field_label(
    incremental: &mut IncrementalDocument,
    field: &NewField,
    rect: &[f32; 4],
    page_id: ObjectId,
) -> Result<ObjectId, AppError> {
    const LABEL_SIZE: f32 = 10.0;
    const LABEL_PADDING: f32 = 4.0;
    let text = field.name.trim();
    let text = if text.is_empty() { "Field" } else { text };
    // Measured, not estimated: the old `chars * 5.0 + 6.0` box was narrower than the 12pt
    // appearance text it held, so the wrapper split "Name:" into "Nam" + "e" and the box's
    // height showed only the first line (hand test 2026-12-27 round 3: labels rendered as
    // "Nam" / "Choos"). The label now uses Helvetica's own advance widths at its own size and
    // a height that holds one line plus its descender.
    let measured = crate::editor::afm::text_width("Helvetica", text, LABEL_SIZE);
    let text_width = measured.unwrap_or(text.chars().count() as f32 * LABEL_SIZE * 0.6);
    let width =
        (text_width + 2.0 * crate::editor::annotate::appearance::FREE_TEXT_INSET + LABEL_PADDING)
            .max(24.0);
    let height = LABEL_SIZE * 1.35;
    let x0 = rect[0];
    let y0 = rect[3] + 2.0;
    let appearance = crate::editor::annotate::appearance::free_text_appearance_sized(
        text,
        width,
        height,
        (0.0, 0.0, 0.0),
        crate::model::FreeTextMode::Textbox,
        LABEL_SIZE,
    );
    let appearance_id = incremental.new_document.add_object(appearance);
    let id = incremental.new_document.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "FreeText",
        "Rect" => Object::Array(vec![
            Object::Real(x0),
            Object::Real(y0),
            Object::Real(x0 + width),
            Object::Real(y0 + height),
        ]),
        "Contents" => pdf_text_object(text),
        "DA" => Object::string_literal(
            crate::editor::annotate::appearance::free_text_da(LABEL_SIZE).into_bytes(),
        ),
        "F" => Object::Integer(4),
        "P" => Object::Reference(page_id),
        "AP" => dictionary! {
            "N" => Object::Reference(appearance_id),
        },
    });
    Ok(id)
}

/// Builds one merged field/widget dictionary (text, checkbox, choice, signature or barcode).
fn build_single_field(
    incremental: &mut IncrementalDocument,
    field: &NewField,
    rect: &[f32; 4],
    page_id: ObjectId,
    shape: &FieldShape,
) -> Result<ObjectId, AppError> {
    let width = rect[2] - rect[0];
    let height = rect[3] - rect[1];
    let rect_array = vec![
        Object::Real(rect[0]),
        Object::Real(rect[1]),
        Object::Real(rect[2]),
        Object::Real(rect[3]),
    ];
    let pdf_type = shape.field_type();
    let mut flags = if field.required { 2_i64 } else { 0 };
    if matches!(shape, FieldShape::Dropdown) {
        flags |= 262_144;
    }
    if shape.barcode().is_some() {
        // A barcode field is a read-only push button: its appearance is the drawing, and a viewer
        // must not regenerate it from `/V` under `/NeedAppearances` (design D3/D10: no field JS,
        // so a value change could not redraw the symbol either).
        flags |= 1 | 65_536;
    }

    let mut dictionary = dictionary! {
        "Type" => "Annot",
        "Subtype" => "Widget",
        "FT" => Object::Name(pdf_type.as_bytes().to_vec()),
        "T" => pdf_text_object(&field.name),
        "Rect" => Object::Array(rect_array),
        "F" => Object::Integer(4),
        "P" => Object::Reference(page_id),
    };
    if flags != 0 {
        dictionary.set("Ff", Object::Integer(flags));
    }

    match shape {
        FieldShape::Checkbox => {
            let on_id = incremental
                .new_document
                .add_object(field_appearance(width, height, true));
            let off_id = incremental
                .new_document
                .add_object(field_appearance(width, height, false));
            dictionary.set(
                "AP",
                dictionary! {
                    "N" => dictionary! {
                        "Yes" => Object::Reference(on_id),
                        "Off" => Object::Reference(off_id),
                    },
                },
            );
            dictionary.set("AS", Object::Name(b"Off".to_vec()));
            dictionary.set("V", Object::Name(b"Off".to_vec()));
            dictionary.set("DA", Object::string_literal(b"/Helv 12 Tf 0 g".to_vec()));
        }
        FieldShape::BarcodeQr | FieldShape::BarcodePdf417 => {
            let symbology = shape.barcode().expect("barcode shape");
            let matrix = barcode::encode(symbology, &field.data)?;
            let appearance_id = incremental
                .new_document
                .add_object(barcode::appearance(symbology, &matrix, width, height));
            dictionary.set(
                "AP",
                dictionary! { "N" => Object::Reference(appearance_id) },
            );
            dictionary.set("V", pdf_text_object(&field.data));
            dictionary.set(
                "DocuProBarcode",
                Object::Name(symbology.marker().as_bytes().to_vec()),
            );
        }
        _ => {
            let appearance_id = incremental
                .new_document
                .add_object(field_appearance(width, height, false));
            dictionary.set(
                "AP",
                dictionary! { "N" => Object::Reference(appearance_id) },
            );
            if matches!(
                shape,
                FieldShape::Text | FieldShape::List | FieldShape::Dropdown
            ) {
                dictionary.set("DA", Object::string_literal(b"/Helv 12 Tf 0 g".to_vec()));
            }
            if matches!(shape, FieldShape::List | FieldShape::Dropdown) {
                dictionary.set(
                    "Opt",
                    Object::Array(field.options.iter().map(|o| pdf_text_object(o)).collect()),
                );
            }
        }
    }

    Ok(incremental.new_document.add_object(dictionary))
}

/// Builds a radio group: a parent field carrying `/FT`, `/T`, `/Ff` and `/Kids`, with one widget
/// kid per option stacked inside the requested rectangle.
fn build_radio_group(
    incremental: &mut IncrementalDocument,
    field: &NewField,
    rect: &[f32; 4],
    page_id: ObjectId,
    pdf_type: &str,
) -> Result<(Object, Vec<Object>), AppError> {
    let parent_id = incremental.new_document.new_object_id();
    let flags = 32_768 | if field.required { 2 } else { 0 };
    let count = field.options.len();
    let height = rect[3] - rect[1];
    let step = height / count as f32;
    let mut kid_refs = Vec::new();
    let mut annot_refs = Vec::new();

    for (index, option) in field.options.iter().enumerate() {
        let y1 = rect[3] - step * index as f32;
        let y0 = y1 - step;
        let width = rect[2] - rect[0];
        let kid_height = y1 - y0;
        let on_id = incremental
            .new_document
            .add_object(field_appearance(width, kid_height, true));
        let off_id = incremental
            .new_document
            .add_object(field_appearance(width, kid_height, false));
        let kid = incremental.new_document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Widget",
            "Rect" => Object::Array(vec![
                Object::Real(rect[0]),
                Object::Real(y0),
                Object::Real(rect[2]),
                Object::Real(y1),
            ]),
            "F" => Object::Integer(4),
            "P" => Object::Reference(page_id),
            "Parent" => Object::Reference(parent_id),
            "AS" => Object::Name(b"Off".to_vec()),
            "AP" => dictionary! {
                "N" => dictionary! {
                    option.as_bytes().to_vec() => Object::Reference(on_id),
                    "Off" => Object::Reference(off_id),
                },
            },
        });
        kid_refs.push(Object::Reference(kid));
        annot_refs.push(Object::Reference(kid));
    }

    let parent = dictionary! {
        "FT" => Object::Name(pdf_type.as_bytes().to_vec()),
        "T" => pdf_text_object(&field.name),
        "Ff" => Object::Integer(flags),
        "Kids" => Object::Array(kid_refs),
        "V" => Object::Name(b"Off".to_vec()),
    };
    incremental
        .new_document
        .set_object(parent_id, Object::Dictionary(parent));

    Ok((Object::Reference(parent_id), annot_refs))
}

/// One value the caller wants written into one field.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FillValue {
    /// The fully qualified field name, as [`FormField::name`] reports it.
    pub name: String,
    /// For `/Tx`, the text. For `/Btn`, the on-state name. For `/Ch`, the option text.
    pub value: String,
}

/// The result of a successful fill.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FillOutcome {
    /// Where the filled copy was written.
    pub path: String,
    /// How many fields were actually written.
    pub filled: usize,
}

/// Writes `values` into the form and saves an incrementally-appended copy at `target`.
///
/// `exists` is the caller's collision probe, so this module does not touch the filesystem to
/// decide a name — the same discipline `save::next_edited_path` uses.
///
/// # The order of operations, and why
///
/// 1. **Every value is validated against the document before anything is written.** A fill that
///    half-succeeded would leave the caller with a file changed in ways they did not ask for, and
///    I-F2 forbids writing a name or value the document does not carry. So an unknown field name, a
///    read-only field, or a value outside a field's legal set refuses the whole fill and no file is
///    produced.
/// 2. **The source is preserved as revision one.** The write is an incremental append (D-F4), so
///    every byte before the append is the original's.
/// 3. **The result is re-opened and each field read back** (I-F1). A write that reports success and
///    did not stick is the specific failure this phase exists to prevent, and PDFium's
///    `set_checked` returning `Ok` while changing nothing is the measured precedent for it.
pub fn fill_to<F>(
    source: &Path,
    target: &Path,
    values: &[FillValue],
    exists: F,
) -> Result<FillOutcome, AppError>
where
    F: Fn(&Path) -> bool,
{
    let mut form = open(source)?;
    form.fill_and_save(target, values, exists)
}

/// The field values a document currently carries, one per named field that has a `/V`.
///
/// This is what a form-data export writes: the values the *document* holds, not the values a
/// caller asked for, so a fill that did not stick cannot be exported as if it had.
pub fn exportable_values(form: &OpenForm) -> BTreeMap<String, String> {
    form.fields()
        .iter()
        .filter_map(|field| {
            field
                .value
                .as_ref()
                .map(|value| (field.name.clone(), value.clone()))
        })
        .collect()
}

/// Plans a form-data import: one [`FillValue`] per value naming a **fillable** field of `form`,
/// and the count of values left out because they name no fillable field.
///
/// A form-data file may come from another document or another viewer and carry names this form
/// does not have; the caller reports the skipped count rather than pretending every value landed.
pub fn plan_fill_from_values(
    form: &OpenForm,
    values: &BTreeMap<String, String>,
) -> (Vec<FillValue>, usize) {
    let mut fills = Vec::new();
    let mut skipped = 0usize;
    for (name, value) in values {
        match form.field(name) {
            Some(field) if field.is_fillable() => fills.push(FillValue {
                name: name.clone(),
                value: value.clone(),
            }),
            _ => skipped += 1,
        }
    }
    (fills, skipped)
}

impl OpenForm {
    /// Validates, writes, and verifies. See [`fill_to`] for the order and why.
    fn fill_and_save<F>(
        &mut self,
        target: &Path,
        values: &[FillValue],
        exists: F,
    ) -> Result<FillOutcome, AppError>
    where
        F: Fn(&Path) -> bool,
    {
        if values.is_empty() {
            return Err(AppError::Other(
                "no form values were supplied, so there is nothing to fill".to_string(),
            ));
        }

        // 0. The certification gate, before anything else touches the document. The 2026-11-14
        //    ruling permits form fill at `P=2` and `P=3` and refuses it at `P=1`, so a certified
        //    document is not refused wholesale -- only the level that forbids filling is. Called
        //    first rather than last because the refusal has to name the level before the user has
        //    had a file written, and because a `P=1` document must not be validated against either:
        //    the answer is no regardless of what the values are.
        let level = crate::editor::signature::verify::enforceable_level(
            &self.source_bytes,
            self.source_path.as_deref().unwrap_or_else(|| Path::new("")),
        );
        crate::editor::signature::editpolicy::check(
            level,
            crate::editor::signature::editpolicy::EditKind::FormFill,
        )?;

        // 1. Validate everything first, so a refusal leaves no half-written file.
        let mut writes = Vec::new();
        for value in values {
            writes.push(self.validate(value)?);
        }

        // 2. Append one revision. `create_from` keeps the source bytes verbatim as revision one.
        let bytes = self.append_revision(&writes)?;

        // 3. Re-open the *saved bytes* and read each field back. Verifying against `self.document`
        //    would prove nothing: it is the in-memory document the write was built in, so a bug that
        //    wrote to the wrong object id would still read back correctly there. The claim being
        //    made is about the file, so the check is made on the file.
        let readback = open_bytes(bytes.clone())?;
        verify_writes(&readback, &writes)?;

        let final_path = if exists(target) {
            crate::editor::save::next_edited_path(target, exists)?
        } else {
            target.to_path_buf()
        };
        crate::editor::save::write_atomically(&final_path, &bytes)?;

        Ok(FillOutcome {
            path: final_path.to_string_lossy().to_string(),
            filled: writes.len(),
        })
    }

    /// Checks one requested value against this document, or refuses.
    fn validate(&self, value: &FillValue) -> Result<PlannedWrite, AppError> {
        let field = self
            .field(&value.name)
            .ok_or_else(|| AppError::FormFieldNotFound {
                name: value.name.clone(),
            })?;

        if field.read_only {
            return Err(AppError::FormFieldReadOnly {
                name: value.name.clone(),
            });
        }

        let locations =
            self.locations
                .get(&value.name)
                .ok_or_else(|| AppError::FormFieldNotFound {
                    name: value.name.clone(),
                })?;

        match field.field_type.as_str() {
            "Tx" => Ok(PlannedWrite {
                name: value.name.clone(),
                kind: WriteKind::Text(value.value.clone()),
                expected: Expected::Text(value.value.clone()),
                field_id: locations.field_id,
                widget_ids: locations.widget_ids.clone(),
            }),
            "Btn" => {
                // D-F3/I-F2: the legal states are the ones the document's `/AP /N` names. `Off` is
                // always writable even though it is not listed, because clearing a checkbox is a
                // legitimate fill and its state name is fixed by the format rather than chosen.
                let legal =
                    value.value == "Off" || field.states.iter().any(|state| state == &value.value);
                if !legal {
                    let mut allowed = vec!["Off".to_string()];
                    allowed.extend(field.states.iter().cloned());
                    return Err(AppError::FormFieldValueNotAllowed {
                        value: value.value.clone(),
                        allowed: allowed.join(", "),
                    });
                }
                Ok(PlannedWrite {
                    name: value.name.clone(),
                    kind: WriteKind::Button(value.value.clone()),
                    expected: Expected::Button(value.value.clone()),
                    field_id: locations.field_id,
                    widget_ids: locations.widget_ids.clone(),
                })
            }
            "Ch" => {
                // A combo may be edited (`/Ff` bit 19), in which case a value outside `/Opt` is
                // legal; otherwise the option list is the whole legal set.
                let editable = field.flags & 262_144 != 0;
                let index = field
                    .options
                    .iter()
                    .position(|option| option == &value.value);
                if index.is_none() && !editable {
                    return Err(AppError::FormFieldValueNotAllowed {
                        value: value.value.clone(),
                        allowed: field.options.join(", "),
                    });
                }
                Ok(PlannedWrite {
                    name: value.name.clone(),
                    kind: WriteKind::Choice {
                        value: value.value.clone(),
                        index: index.map(|index| index as i64),
                    },
                    expected: Expected::Text(value.value.clone()),
                    field_id: locations.field_id,
                    widget_ids: locations.widget_ids.clone(),
                })
            }
            other => Err(AppError::Other(format!(
                "the field \"{}\" is of type /{other}, which this build cannot fill",
                value.name
            ))),
        }
    }

    /// Builds the appended revision and serialises the source plus that revision.
    fn append_revision(&self, writes: &[PlannedWrite]) -> Result<Vec<u8>, AppError> {
        let previous = Document::load_mem(&self.source_bytes)
            .map_err(|error| AppError::Other(format!("could not open PDF: {error}")))?;
        let mut incremental = IncrementalDocument::create_from(self.source_bytes.clone(), previous);

        // The catalog must be staged before any field, because `/NeedAppearances` lands on it and a
        // field's own parent chain is reached through it. Staging twice is a no-op (`opt_clone`
        // checks), so the order is safe to state in one place.
        let catalog_id = incremental
            .get_prev_documents()
            .trailer
            .get(b"Root")
            .and_then(Object::as_reference)
            .map_err(|_| AppError::Other("this document has no catalog".to_string()))?;

        for write in writes {
            incremental
                .opt_clone_object_to_new_document(write.field_id)
                .map_err(|error| {
                    AppError::Other(format!("could not stage the field dictionary: {error}"))
                })?;
            for widget in &write.widget_ids {
                incremental
                    .opt_clone_object_to_new_document(*widget)
                    .map_err(|error| {
                        AppError::Other(format!("could not stage the widget dictionary: {error}"))
                    })?;
            }

            // The field dictionary carries `/V`; the widgets carry `/AS`. They are the same object
            // for a merged field, which is why both are set through the same lookup rather than
            // assuming two distinct ids.
            let field_dictionary = incremental
                .new_document
                .get_object_mut(write.field_id)
                .and_then(Object::as_dict_mut)
                .map_err(|_| AppError::Other("the field is not a dictionary".to_string()))?;
            write.apply_to_field(field_dictionary);

            for widget in &write.widget_ids {
                // `/AP` is resolved against the *previous* document: the staged widget is a clone
                // whose `/AP` still points at objects in the original revision, which is where the
                // appearance streams live. Resolving it against the new document would find nothing
                // and silently write `Off` for a state `Off`-only check — the check has to see the
                // same streams a reader will (D9).
                let states = incremental
                    .get_prev_documents()
                    .get_object(*widget)
                    .ok()
                    .and_then(|object| object.as_dict().ok())
                    .map(|original| appearance_states(incremental.get_prev_documents(), original))
                    .unwrap_or_default();

                let widget_dictionary = incremental
                    .new_document
                    .get_object_mut(*widget)
                    .and_then(Object::as_dict_mut)
                    .map_err(|_| AppError::Other("the widget is not a dictionary".to_string()))?;
                write.apply_to_widget(widget_dictionary, &states);
            }
        }

        set_need_appearances(&mut incremental, catalog_id)?;

        let mut bytes = Vec::new();
        incremental.save_to(&mut bytes).map_err(|error| {
            AppError::Other(format!("could not append the fill revision: {error}"))
        })?;
        Ok(bytes)
    }
}

/// Sets `/AcroForm /NeedAppearances true` in the appended revision.
///
/// `/NeedAppearances` tells a viewer to regenerate the appearances itself. It is written because
/// our `/AP` update is a *choice* of the existing streams, not a redraw: a text field's appearance
/// stream still draws the old value, so a viewer that trusted `/AP` verbatim would show stale ink.
/// Setting the flag is the format's way of saying "recompute these", and it is what makes the tick
/// appear without this build shipping a text layout engine.
fn set_need_appearances(
    incremental: &mut IncrementalDocument,
    catalog_id: ObjectId,
) -> Result<(), AppError> {
    incremental
        .opt_clone_object_to_new_document(catalog_id)
        .map_err(|error| AppError::Other(format!("could not stage the catalog: {error}")))?;

    // An `/AcroForm` may be a direct dictionary or a reference. A referenced form lives in the
    // previous revision, so writing through the reference would edit an object this revision does
    // not contain and the change would be dropped on save. Copy it forward and write it inline.
    let previous = incremental.get_prev_documents();
    let previous_form = previous
        .get_object(catalog_id)
        .ok()
        .and_then(|catalog| catalog.as_dict().ok())
        .and_then(|catalog| catalog.get(b"AcroForm").ok())
        .and_then(|form| match form {
            Object::Reference(id) => previous
                .get_object(*id)
                .ok()
                .and_then(|form| form.as_dict().ok())
                .cloned(),
            other => other.as_dict().ok().cloned(),
        })
        .unwrap_or_default();

    let mut form = previous_form;
    form.set("NeedAppearances", Object::Boolean(true));

    let catalog = incremental
        .new_document
        .get_object_mut(catalog_id)
        .and_then(Object::as_dict_mut)
        .map_err(|_| AppError::Other("the catalog is not a dictionary".to_string()))?;
    catalog.set("AcroForm", Object::Dictionary(form));
    Ok(())
}

/// I-F1: every write must be visible in a re-read of the saved bytes, or the fill fails.
///
/// A free function rather than a loop inside [`OpenForm::fill_and_save`] so the refusal can be
/// tested against a readback that deliberately disagrees with a write. Inline, the only way to reach
/// this branch would be a writer bug, so the guard would be untestable and its absence invisible —
/// which is exactly how PDFium's `set_checked` shipped returning `Ok` over an unchanged file.
fn verify_writes(readback: &OpenForm, writes: &[PlannedWrite]) -> Result<(), AppError> {
    for write in writes {
        let Some(field) = readback.field(&write.name) else {
            return Err(AppError::FormFillDidNotPersist {
                name: write.name.clone(),
                found: "no such field".to_string(),
            });
        };
        if !write.satisfied_by(field) {
            return Err(AppError::FormFillDidNotPersist {
                name: write.name.clone(),
                found: field
                    .value
                    .clone()
                    .map(|value| format!("{value:?}"))
                    .unwrap_or_else(|| "no value".to_string()),
            });
        }
    }
    Ok(())
}

/// A validated write, ready to be applied.
struct PlannedWrite {
    name: String,
    kind: WriteKind,
    expected: Expected,
    field_id: ObjectId,
    widget_ids: Vec<ObjectId>,
}

enum WriteKind {
    Text(String),
    Button(String),
    Choice { value: String, index: Option<i64> },
}

/// What a read-back has to show for the write to count as persisted.
enum Expected {
    Text(String),
    Button(String),
}

impl PlannedWrite {
    /// `/V` on the field dictionary.
    fn apply_to_field(&self, dictionary: &mut lopdf::Dictionary) {
        match &self.kind {
            WriteKind::Text(text) | WriteKind::Choice { value: text, .. } => {
                // `Object::string_literal`, not `Object::from(&str)`: `From<String>` produces a
                // *name*, so the obvious spelling writes `/V /hello` instead of `/V (hello)`.
                dictionary.set("V", Object::string_literal(text.as_bytes()));
            }
            WriteKind::Button(state) => {
                // `/V /Off` and `/V /Yes` are names, not strings — the format says so, and a reader
                // comparing names to `/AP` keys would not match a string.
                dictionary.set("V", Object::Name(state.as_bytes().to_vec()));
            }
        }
        if let WriteKind::Choice { index, .. } = &self.kind {
            // `/I` and `/V` have to agree: a viewer shows the one its own logic prefers, so a
            // multi-select list with a fresh `/V` and a stale `/I` highlights the old row.
            match index {
                Some(index) => dictionary.set("I", Object::Array(vec![Object::Integer(*index)])),
                None => {
                    dictionary.remove(b"I");
                }
            }
        }
    }

    /// `/AS` on the widget dictionary, for a button.
    ///
    /// A text field's `/AS` is not a thing: `/AS` selects an appearance stream's state, which only a
    /// button has. Writing it there would add a key no reader consults.
    ///
    /// A widget takes the requested state **only when its own `/AP /N` draws it**; otherwise it is
    /// set `Off`. A radio group is why. Its kids each name one option (`/red`, `/blue`), so writing
    /// `/AS /blue` to every kid tells the red kid to show a stream its `/AP` does not contain — the
    /// measured result is a group with the tick under both options. `Off` is always a legal `/AS`
    /// because every button's appearance dictionary carries an `/Off` entry.
    ///
    /// `states` is passed in rather than read from `dictionary` because the dictionary being
    /// written is a staged clone whose `/AP` still resolves in the previous revision (D9).
    fn apply_to_widget(&self, dictionary: &mut lopdf::Dictionary, states: &[String]) {
        let WriteKind::Button(state) = &self.kind else {
            return;
        };
        let drawable = state == "Off" || states.iter().any(|s| s == state);
        let written = if drawable { state.as_str() } else { "Off" };
        dictionary.set("AS", Object::Name(written.as_bytes().to_vec()));
    }

    /// Whether a re-read field shows what was written.
    fn satisfied_by(&self, field: &FormField) -> bool {
        match &self.expected {
            Expected::Text(text) => field.value.as_deref() == Some(text.as_str()),
            // A checked button is shown by its `/V`. The `/AS` is what the pixels come from and is
            // asserted separately, by the rendered-pixel gate; `/V` is the claim this reads.
            Expected::Button(state) => field.value.as_deref() == Some(state.as_str()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::testpdf;

    fn open_fixture(bytes: Vec<u8>) -> OpenForm {
        open_bytes(bytes).expect("the fixture opens")
    }

    fn fixture_bytes(document: Document) -> Vec<u8> {
        testpdf::bytes(&document)
    }

    /// The three button spellings must each be read back as the document wrote them.
    ///
    /// This is the read half of D-F3. A writer that got its state names from a constant would pass
    /// a test against one fixture; asserting all three here is what makes the constant fail.
    #[test]
    fn every_button_spelling_is_read_from_the_documents_ap_dictionary() {
        for (spelling, build) in [
            ("Yes", testpdf::form_checkbox_yes as fn() -> Document),
            ("On", testpdf::form_checkbox_on),
            ("yes", testpdf::form_checkbox_lowercase_yes),
        ] {
            let form = open_fixture(fixture_bytes(build()));
            let field = form
                .field("agree")
                .unwrap_or_else(|| panic!("the {spelling} fixture has a field named agree"));
            assert_eq!(
                field.states,
                vec![spelling.to_string()],
                "the on-state of the {spelling} fixture must be read from /AP /N, not assumed"
            );
            assert_eq!(field.field_type, "Btn");
            assert_eq!(field.value.as_deref(), Some("Off"));
            assert!(!field.radio, "a lone checkbox is not a radio group");
        }
    }

    /// A radio group's states come from its kids, and `/Ff` bit 16 comes from its parent.
    ///
    /// Reading the parent alone yields no states at all — which is exactly the bug this asserts
    /// against, so the test names it.
    #[test]
    fn a_radio_groups_states_are_the_union_of_its_kids_appearances() {
        let form = open_fixture(fixture_bytes(testpdf::form_radio_group()));
        let field = form.field("color").expect("the radio group is named color");
        assert_eq!(field.field_type, "Btn");
        assert!(
            field.radio,
            "/Ff bit 16 on the parent is what makes this a radio group rather than two checkboxes"
        );
        assert_eq!(
            field.states,
            vec!["red".to_string(), "blue".to_string()],
            "each option name comes from its own kid widget's /AP /N"
        );
        assert_eq!(field.rects.len(), 2, "one rect per kid widget");
    }

    /// `Off` is never offered as a value to fill with.
    ///
    /// It is a state the writer has to be able to *write* (to clear a checkbox), but it is not a
    /// choice from a list of the field's values, and mixing the two makes "the value you picked"
    /// indistinguishable from "nothing is selected".
    #[test]
    fn the_off_state_is_not_listed_as_a_fill_value() {
        let form = open_fixture(fixture_bytes(testpdf::form_checkbox_yes()));
        let field = form.field("agree").expect("field");
        assert!(
            !field.states.iter().any(|state| state == "Off"),
            "Off is every button's unselected state, not a value the user picks: {:?}",
            field.states
        );
    }

    #[test]
    fn an_indirect_appearance_dictionary_still_yields_its_states() {
        // D9. `/AP<</N 12 0 R>>` is legal and ordinary producer output; a lookup that stops at the
        // reference finds an opaque object, reports no states, and leaves the checkbox untickable
        // with no error anywhere — exactly how the reported defect looked.
        let form = open_fixture(fixture_bytes(testpdf::form_checkbox_indirect_n()));
        let field = form.field("agree").expect("field");
        assert_eq!(
            field.states,
            vec!["Yes".to_string()],
            "a states dictionary reached through a reference must still be read: {:?}",
            field.states
        );
        // And the widget still places, so the box is drawn where the click can reach it.
        assert_eq!(field.rects.len(), 1, "the widget must still have a rect");
        assert_eq!(
            field.rect_pages,
            vec![Some(0)],
            "and still resolve to its page"
        );
    }

    #[test]
    fn an_indirect_ap_dictionary_still_yields_its_states() {
        // The other hop: `/AP n 0 R` with `/N` inline. One fixture cannot prove both, because a
        // reader can dereference the outer level and still miss the inner one.
        let form = open_fixture(fixture_bytes(testpdf::form_checkbox_indirect_ap()));
        let field = form.field("agree").expect("field");
        assert_eq!(
            field.states,
            vec!["Yes".to_string()],
            "an /AP reached through a reference must still be read: {:?}",
            field.states
        );
    }

    #[test]
    fn an_indirect_appearance_widget_can_be_filled_and_reads_back() {
        // The writer shares the reader's blindness, so this is the half that proves a tick can
        // *persist*: fill through an indirect `/AP /N`, then re-read the written file.
        for document in [
            testpdf::form_checkbox_indirect_n(),
            testpdf::form_checkbox_indirect_ap(),
        ] {
            let dir = tempfile::tempdir().expect("temp dir");
            let source = dir.path().join("source.pdf");
            let target = dir.path().join("filled.pdf");
            std::fs::write(&source, testpdf::bytes(&document)).expect("write fixture");

            let outcome = fill_to(
                &source,
                &target,
                &[FillValue {
                    name: "agree".to_string(),
                    value: "Yes".to_string(),
                }],
                |path| path.exists(),
            )
            .expect("a fill against an indirect appearance must not be refused");

            let back = open_bytes(std::fs::read(&outcome.path).expect("read back"))
                .expect("the filled copy opens");
            let field = back.field("agree").expect("field");
            assert_eq!(
                field.value.as_deref(),
                Some("Yes"),
                "the tick must persist, not fall back to Off: {:?}",
                field.value
            );

            // `/V` alone is not the claim: the pixels come from `/AS`, and a writer that had to
            // fall back to `Off` because it could not read the indirect `/AP` would still pass a
            // `/V`-only assertion on a file whose appearance says otherwise.
            let written = Document::load(&outcome.path).expect("reopen the written file");
            let states: Vec<String> = written
                .objects
                .values()
                .filter_map(|object| object.as_dict().ok())
                .filter(|dictionary| {
                    dictionary
                        .get(b"Subtype")
                        .and_then(Object::as_name)
                        .map(|name| name == b"Widget")
                        .unwrap_or(false)
                })
                .map(|dictionary| {
                    dictionary
                        .get(b"AS")
                        .and_then(Object::as_name)
                        .map(|name| String::from_utf8_lossy(name).to_string())
                        .unwrap_or_else(|_| "<none>".to_string())
                })
                .collect();
            assert_eq!(
                states,
                vec!["Yes".to_string()],
                "the widget's /AS must name the state that was written: {states:?}"
            );
        }
    }

    /// The D9 acceptance shape, end to end: a tick through an indirect `/AP /N` produces exactly
    /// one sibling copy, leaves the original byte-identical, and the copy reads back ticked.
    ///
    /// Separate from `an_indirect_appearance_widget_can_be_filled_and_reads_back` because that one
    /// proves the *value* survives; this one proves the *file arrangement* the user asked for — one
    /// new file beside the original, never over it (P2-D2), and never two because the command was
    /// driven twice.
    #[test]
    fn an_indirect_tick_writes_exactly_one_sibling_copy_and_leaves_the_original_alone() {
        for document in [
            testpdf::form_checkbox_indirect_n(),
            testpdf::form_checkbox_indirect_ap(),
        ] {
            let dir = tempfile::tempdir().expect("temp dir");
            let source = dir.path().join("form.pdf");
            let source_bytes = testpdf::bytes(&document);
            std::fs::write(&source, &source_bytes).expect("write fixture");

            // The same target-selection the command uses, so "one copy" is the real naming rule
            // rather than a name this test invented.
            let target =
                crate::editor::save::next_edited_path(&source, |candidate| candidate.exists())
                    .expect("a target must be available");

            fill_to(
                &source,
                &target,
                &[FillValue {
                    name: "agree".to_string(),
                    value: "Yes".to_string(),
                }],
                |path| path.exists(),
            )
            .expect("an indirect tick must be written");

            // Exactly one file was added to the directory, and it is not the original.
            let mut pdfs: Vec<String> = std::fs::read_dir(dir.path())
                .expect("read the directory")
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().to_string())
                .filter(|name| name.ends_with(".pdf"))
                .collect();
            pdfs.sort();
            assert_eq!(
                pdfs,
                vec!["form (edited 1).pdf".to_string(), "form.pdf".to_string()],
                "one sibling copy, not two and not an overwrite: {pdfs:?}"
            );

            // The original is untouched, byte for byte.
            assert_eq!(
                std::fs::read(&source).expect("read the original"),
                source_bytes,
                "the user's original must not be written to"
            );

            // And the copy is the one a viewer will show ticked.
            let back =
                open_bytes(std::fs::read(&target).expect("read the copy")).expect("the copy opens");
            assert_eq!(
                back.field("agree")
                    .and_then(|field| field.value.clone())
                    .as_deref(),
                Some("Yes"),
                "reopening the copy must show the tick"
            );
        }
    }

    #[test]
    fn an_indirect_name_value_and_rect_are_all_resolved() {
        // Each of `/T`, `/V` and `/Rect` is a separate hop, and reportlab writes `/T` and `/Rect`
        // through references. A reader that handles `/AP` but not these loses the field's name, its
        // value, or the place to draw it — three different silent failures from one cause.
        let form = open_fixture(fixture_bytes(testpdf::form_checkbox_indirect_entries()));
        let field = form
            .field("agree")
            .expect("the field must be named through /T n 0 R");
        assert_eq!(
            field.value.as_deref(),
            Some("Off"),
            "the value must be read through /V n 0 R: {:?}",
            field.value
        );
        assert_eq!(
            field.rects,
            vec![[72.0, 700.0, 86.0, 714.0]],
            "the rect must be read through /Rect n 0 R: {:?}",
            field.rects
        );
        assert_eq!(
            field.rect_pages,
            vec![Some(0)],
            "and still place on its page"
        );
        assert_eq!(
            field.states,
            vec!["Yes".to_string()],
            "and its states still enumerate: {:?}",
            field.states
        );
    }

    #[test]
    fn text_fields_carry_their_type_flags_and_rects() {
        let form = open_fixture(fixture_bytes(testpdf::form_text_fields()));
        let names: Vec<&str> = form.fields().iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["given", "notes"]);

        let given = form.field("given").expect("given");
        assert_eq!(given.field_type, "Tx");
        assert_eq!(given.value, None, "an empty field carries no /V");
        assert!(given.is_fillable());
        assert_eq!(given.rects.len(), 1);

        let notes = form.field("notes").expect("notes");
        assert_eq!(
            notes.flags & 4096,
            4096,
            "the multi-line fixture must set /Ff bit 13, or the multi-line path is untested"
        );
    }

    #[test]
    fn choice_fields_expose_their_options_and_selected_indices() {
        let form = open_fixture(fixture_bytes(testpdf::form_choice_fields()));

        let pick = form.field("pick").expect("the combo");
        assert_eq!(pick.field_type, "Ch");
        assert_eq!(pick.options, vec!["alpha", "bravo", "charlie"]);
        assert_eq!(pick.value, None, "the combo starts empty");
        assert!(pick.selected_indices.is_empty());

        let many = form.field("many").expect("the list");
        assert_eq!(many.flags & 2_097_152, 2_097_152, "multi-select");
        assert_eq!(many.selected_indices, vec![1]);
        assert_eq!(
            many.value.as_deref(),
            Some("bravo"),
            "/I and /V must agree, or a write that updated one would look correct here"
        );
    }

    #[test]
    fn a_read_only_field_is_listed_but_not_fillable() {
        let form = open_fixture(fixture_bytes(testpdf::form_read_only_field()));
        let locked = form.field("locked").expect("locked");
        assert!(locked.read_only, "/Ff bit 1");
        assert!(
            !locked.is_fillable(),
            "I-F4: a read-only field must be refused, so it must not read as fillable"
        );
    }

    /// D-F6: an XFA form is refused by name rather than half-filled.
    #[test]
    fn an_xfa_form_is_refused_rather_than_partially_filled() {
        let error = open_bytes(fixture_bytes(testpdf::form_with_xfa()))
            .expect_err("an XFA form must not open for filling");
        assert_eq!(
            error.code(),
            "XFA_FORM_UNSUPPORTED",
            "the refusal must name itself, not surface as a generic parse failure"
        );
    }

    /// D5: a document with no form is refused by name, not opened as an empty form.
    ///
    /// This test previously asserted the opposite — `a_document_without_a_form_has_no_fields`, which
    /// treated the empty list as a valid result. That contract was the defect: the surface opened and
    /// showed nothing, which a user reads as a broken app rather than as a document with no form. The
    /// real-world report that overturned it was a flat LEA Berlin government form.
    #[test]
    fn a_document_without_a_form_is_refused_by_name() {
        let error = open_bytes(fixture_bytes(testpdf::blank_page()))
            .expect_err("a flat document must not open as an empty form");
        assert_eq!(
            error.code(),
            "NO_FILLABLE_FORM_FIELDS",
            "the refusal must name itself, not surface as an empty field list"
        );
    }

    /// D5, the second shape: an `/AcroForm` exists but contributes no placeable field.
    ///
    /// Distinct from the case above because the walk takes a different path — it finds a form
    /// dictionary and an empty `/Fields` rather than no form at all — and a guard that only tested
    /// the first shape would pass while this one still opened silently.
    #[test]
    fn a_form_with_no_fields_is_refused_by_name() {
        let error = open_bytes(fixture_bytes(testpdf::form_with_empty_fields_array()))
            .expect_err("an empty /AcroForm must not open as an empty form");
        assert_eq!(error.code(), "NO_FILLABLE_FORM_FIELDS");
    }

    /// D5 must not swallow the case it does *not* cover: a form whose fields are all read-only.
    ///
    /// D-F7 lists a read-only field so the user can see it and refuses the *write* instead. A
    /// refusal-to-open keyed on "nothing is writable" would pass the two tests above and still break
    /// this one, which is why the check is on the field list being empty rather than on fillability.
    #[test]
    fn an_all_read_only_form_still_opens() {
        let form = open_fixture(fixture_bytes(testpdf::form_read_only_field()));
        assert!(
            !form.fields().is_empty(),
            "D-F7: read-only fields are listed, not hidden; only the write is refused"
        );
        assert!(
            form.fields().iter().all(|field| !field.is_fillable()),
            "and none of them reads as fillable"
        );
    }

    /// D5 on the *fill command path*: asking to fill a flat document is refused, and writes nothing.
    ///
    /// The `open`-level tests above prove the read surface refuses; this one proves the same refusal
    /// reaches a caller that goes straight to `fill_to`, which is the shape a command uses. It also
    /// asserts no file appeared: a refusal that still produced output would leave the user with a
    /// copy they did not ask for, and the "no half-written file" promise is only about the write.
    #[test]
    fn filling_a_document_with_no_form_fields_is_refused_and_writes_nothing() {
        let dir = tempfile::tempdir().expect("temp dir");
        let source = dir.path().join("flat.pdf");
        let target = dir.path().join("filled.pdf");
        std::fs::write(&source, testpdf::bytes(&testpdf::blank_page())).expect("write fixture");

        let error = fill_to(
            &source,
            &target,
            &[FillValue {
                name: "given".to_string(),
                value: "anything".to_string(),
            }],
            |path| path.exists(),
        )
        .expect_err("a flat document must not accept a fill");

        assert_eq!(
            error.code(),
            "NO_FILLABLE_FORM_FIELDS",
            "the fill path must refuse by name, not report a missing field"
        );
        assert!(
            !target.exists(),
            "a refused fill must not leave a file behind at the target path"
        );
    }

    /// §10.1: a widget's page comes from `/P`, and it is the page `/P` names, not page 0.
    ///
    /// The fixture puts the field on page 2 of 2. A reader that defaulted to zero, or that returned
    /// whichever page it saw first, passes a one-page fixture and fails this one.
    #[test]
    fn a_widgets_page_is_read_from_its_p_entry() {
        let form = open_fixture(fixture_bytes(testpdf::form_field_on_second_page()));
        let field = form.field("second").expect("the field is read");
        assert_eq!(
            field.rect_pages,
            vec![Some(1)],
            "the field is on the second page (zero-based 1), which is what /P says"
        );
    }

    /// §10.1: with `/P` absent, the page's `/Annots` is the authority.
    ///
    /// `/P` is optional in ISO 32000-1, so a producer may omit it. Without this fallback the overlay
    /// draws nothing for a form the user can see — the silent-nothing shape D6 is about.
    #[test]
    fn a_widget_without_a_p_entry_is_placed_by_the_pages_annots() {
        let form = open_fixture(fixture_bytes(testpdf::form_field_without_page_entry()));
        let field = form.field("unstated").expect("the field is read");
        assert_eq!(
            field.rect_pages,
            vec![Some(0)],
            "the widget is listed in the only page's /Annots, so that page is authoritative"
        );
    }

    /// §10.1: a field neither `/P` nor any `/Annots` claims is read, and resolves to no page.
    ///
    /// The alternative — placing it on page 0 — draws an input box over unrelated content, which is
    /// worse than an absent one. Absence has to be carried, not defaulted.
    #[test]
    fn a_widget_on_no_page_is_read_with_no_page_rather_than_placed_on_the_first() {
        let form = open_fixture(fixture_bytes(testpdf::form_field_on_no_page()));
        let field = form
            .field("orphan")
            .expect("the field is still read and listed");
        assert_eq!(
            field.rect_pages,
            vec![None],
            "an unresolvable page must stay unresolved, never default to 0"
        );
        assert_eq!(
            field.rects.len(),
            field.rect_pages.len(),
            "rect_pages is parallel to rects; a length mismatch would misplace every later rect"
        );
    }

    /// §10.1 on the real-producer file: both widgets resolve to the page their `/P` names.
    ///
    /// The synthetic fixtures and a real writer can disagree about anything, so the LibreOffice file
    /// is checked separately. Its two widgets both carry `/P 1 0 R`, so both are page 0.
    #[test]
    fn the_real_producer_file_resolves_every_widget_to_a_page() {
        let source = std::fs::read("tests/fixtures/libreoffice-checkbox-form.pdf")
            .expect("the real-producer fixture is committed");
        let form = open_bytes(source).expect("the fixture opens");
        assert!(!form.fields().is_empty(), "it has fields to resolve");
        for field in form.fields() {
            assert_eq!(
                field.rects.len(),
                field.rect_pages.len(),
                "{}: rect_pages must stay parallel to rects",
                field.name
            );
            assert_eq!(
                field.rect_pages,
                vec![Some(0); field.rects.len()],
                "{}: every widget of this one-page file sits on page 0",
                field.name
            );
        }
    }

    /// §10.1 through the **merge** path: a radio group's two widgets keep their pages aligned.
    ///
    /// A radio group reaches `describe_field` once per kid, so its rects arrive through
    /// `merge_field` rather than a single construction. That is the only path where `rects` and
    /// `rect_pages` are appended in separate calls, so it is the only place they can drift out of
    /// step — and a page list one entry short would put every rect after the gap on the wrong page.
    #[test]
    fn a_merged_radio_group_keeps_each_rect_with_its_own_page() {
        let form = open_fixture(fixture_bytes(testpdf::form_radio_group()));
        let group = form
            .field("color")
            .expect("the group is read once, under its parent name");
        assert_eq!(
            group.rects.len(),
            2,
            "both kids must be listed as rects, or the group shows one target"
        );
        assert_eq!(
            group.rect_pages.len(),
            group.rects.len(),
            "rect_pages must grow with rects through merge, not behind it"
        );
        assert_eq!(
            group.rect_pages,
            vec![Some(0), Some(0)],
            "both kids sit on the single page, and each carries its own page"
        );
    }

    /// I-F1, the phase's first invariant: a fill that reports success has to be readable back.
    ///
    /// Written as a loop over every field type because the failure this guards is not one bug. A
    /// writer can get `/V` right and `/I` wrong, or a button right and a choice wrong, and a single
    /// happy-path test would pass while the other two lie to the user.
    #[test]
    fn every_field_type_reads_back_the_value_that_was_written() {
        type Case = (&'static str, fn() -> Document, &'static str, &'static str);
        let cases: [Case; 4] = [
            ("text", testpdf::form_text_fields, "given", "Ada Lovelace"),
            (
                "multiline",
                testpdf::form_text_fields,
                "notes",
                "line one\nline two",
            ),
            ("checkbox", testpdf::form_checkbox_on, "agree", "On"),
            ("choice", testpdf::form_choice_fields, "pick", "bravo"),
        ];

        for (label, build, field, value) in cases {
            let dir = tempfile::tempdir().expect("temp dir");
            let source = dir.path().join("source.pdf");
            let target = dir.path().join("filled.pdf");
            std::fs::write(&source, testpdf::bytes(&build())).expect("write fixture");

            let outcome = fill_to(
                &source,
                &target,
                &[FillValue {
                    name: field.to_string(),
                    value: value.to_string(),
                }],
                |path| path.exists(),
            )
            .unwrap_or_else(|error| panic!("{label} fill failed: {error}"));

            assert_eq!(outcome.filled, 1, "{label}");
            let readback = open(&std::path::PathBuf::from(&outcome.path))
                .unwrap_or_else(|error| panic!("{label} readback failed: {error}"));
            assert_eq!(
                readback.field(field).and_then(|f| f.value.clone()),
                Some(value.to_string()),
                "{label}: the saved file must carry the value that was written"
            );
        }
    }

    /// D-F4: everything the writer did not write is preserved byte for byte.
    ///
    /// Asserted on the actual bytes rather than on a rendered comparison, because the property is
    /// about the file: a load/mutate/re-serialise writer would pass a render check and still rewrite
    /// every object, destroying signatures and vendor extensions the user never touched. The output
    /// starting with the input verbatim is the whole claim.
    #[test]
    fn a_fill_preserves_the_source_bytes_verbatim_as_its_first_revision() {
        let dir = tempfile::tempdir().expect("temp dir");
        let source = dir.path().join("source.pdf");
        let target = dir.path().join("filled.pdf");
        let source_bytes = testpdf::bytes(&testpdf::form_checkbox_yes());
        std::fs::write(&source, &source_bytes).expect("write fixture");

        let outcome = fill_to(
            &source,
            &target,
            &[FillValue {
                name: "agree".to_string(),
                value: "Yes".to_string(),
            }],
            |path| path.exists(),
        )
        .expect("the fill succeeds");

        let written = std::fs::read(&outcome.path).expect("read the output");
        assert!(
            written.starts_with(&source_bytes),
            "the output must begin with the original file verbatim: {} of {} bytes survived",
            written.len().min(source_bytes.len()),
            source_bytes.len()
        );
        assert!(
            written.len() > source_bytes.len(),
            "an incremental update appends, so the file must have grown"
        );
    }

    /// A second fill of an already-filled file must not lose the first value.
    ///
    /// This is what makes the append genuinely incremental rather than "revision two replaces
    /// revision one": the readback re-reads both revisions, so a lost first write shows up here.
    #[test]
    fn a_second_fill_keeps_the_first_fills_value() {
        let dir = tempfile::tempdir().expect("temp dir");
        let source = dir.path().join("source.pdf");
        let first = dir.path().join("first.pdf");
        let second = dir.path().join("second.pdf");
        std::fs::write(&source, testpdf::bytes(&testpdf::form_text_fields()))
            .expect("write fixture");

        fill_to(
            &source,
            &first,
            &[FillValue {
                name: "given".to_string(),
                value: "Ada".to_string(),
            }],
            |path| path.exists(),
        )
        .expect("first fill");

        fill_to(
            &first,
            &second,
            &[FillValue {
                name: "notes".to_string(),
                value: "second".to_string(),
            }],
            |path| path.exists(),
        )
        .expect("second fill");

        let readback = open(&second).expect("readback");
        assert_eq!(
            readback.field("given").and_then(|f| f.value.clone()),
            Some("Ada".to_string()),
            "the first revision's value must survive the second append"
        );
        assert_eq!(
            readback.field("notes").and_then(|f| f.value.clone()),
            Some("second".to_string())
        );
    }

    /// I-F2: a value outside the field's legal set is refused, and nothing is written.
    #[test]
    fn a_value_the_document_does_not_carry_is_refused_by_name() {
        let dir = tempfile::tempdir().expect("temp dir");
        let source = dir.path().join("source.pdf");
        let target = dir.path().join("filled.pdf");
        std::fs::write(&source, testpdf::bytes(&testpdf::form_checkbox_on()))
            .expect("write fixture");

        let error = fill_to(
            &source,
            &target,
            &[FillValue {
                name: "agree".to_string(),
                value: "Yes".to_string(), // this fixture spells its on-state /On
            }],
            |path| path.exists(),
        )
        .expect_err("a state the /AP dictionary does not name must be refused");

        assert_eq!(error.code(), "FORM_FIELD_VALUE_NOT_ALLOWED");
        assert!(
            error.to_string().contains("On"),
            "the refusal must name the states the document actually has, or the user cannot tell \
             a bug from a typo: {error}"
        );
        assert!(
            !target.exists(),
            "a refusal must leave no file behind: the caller has to be able to retry knowing \
             nothing changed"
        );
    }

    #[test]
    fn an_unknown_field_name_is_refused_and_no_file_is_written() {
        let dir = tempfile::tempdir().expect("temp dir");
        let source = dir.path().join("source.pdf");
        let target = dir.path().join("filled.pdf");
        std::fs::write(&source, testpdf::bytes(&testpdf::form_text_fields()))
            .expect("write fixture");

        let error = fill_to(
            &source,
            &target,
            &[FillValue {
                name: "no_such_field".to_string(),
                value: "x".to_string(),
            }],
            |path| path.exists(),
        )
        .expect_err("I-F2 forbids inventing a field");

        assert_eq!(error.code(), "FORM_FIELD_NOT_FOUND");
        assert!(error.to_string().contains("no_such_field"));
        assert!(!target.exists());
    }

    /// I-F4: a read-only field is refused, and the refusal is distinct from "no such field".
    #[test]
    fn a_read_only_field_is_refused_with_its_own_code() {
        let dir = tempfile::tempdir().expect("temp dir");
        let source = dir.path().join("source.pdf");
        let target = dir.path().join("filled.pdf");
        std::fs::write(&source, testpdf::bytes(&testpdf::form_read_only_field()))
            .expect("write fixture");

        let error = fill_to(
            &source,
            &target,
            &[FillValue {
                name: "locked".to_string(),
                value: "changed".to_string(),
            }],
            |path| path.exists(),
        )
        .expect_err("a read-only field must not be filled");

        assert_eq!(
            error.code(),
            "FORM_FIELD_READ_ONLY",
            "distinct from FORM_FIELD_NOT_FOUND: the field is there, it just cannot be changed"
        );
        assert!(!target.exists());
    }

    /// One bad value in a batch refuses the whole batch, so a fill is all-or-nothing.
    #[test]
    fn one_bad_value_refuses_the_whole_batch_rather_than_writing_the_good_ones() {
        let dir = tempfile::tempdir().expect("temp dir");
        let source = dir.path().join("source.pdf");
        let target = dir.path().join("filled.pdf");
        std::fs::write(&source, testpdf::bytes(&testpdf::form_text_fields()))
            .expect("write fixture");

        let error = fill_to(
            &source,
            &target,
            &[
                FillValue {
                    name: "given".to_string(),
                    value: "Ada".to_string(),
                },
                FillValue {
                    name: "missing".to_string(),
                    value: "x".to_string(),
                },
            ],
            |path| path.exists(),
        )
        .expect_err("the batch contains an unknown field");

        assert_eq!(error.code(), "FORM_FIELD_NOT_FOUND");
        assert!(
            !target.exists(),
            "the valid first value must not have been written: a half-applied fill is a file \
             changed in ways the caller did not ask for"
        );
    }

    /// A choice write has to keep `/I` and `/V` in step.
    ///
    /// The fixture's list starts on option 1 with a matching `/V`. Writing option 2 and updating
    /// only `/V` leaves a viewer that trusts `/I` highlighting "bravo" while the text says
    /// "charlie" — a disagreement the value-only check would not see, so this asserts both.
    #[test]
    fn a_choice_write_updates_the_selected_index_with_the_value() {
        let dir = tempfile::tempdir().expect("temp dir");
        let source = dir.path().join("source.pdf");
        let target = dir.path().join("filled.pdf");
        std::fs::write(&source, testpdf::bytes(&testpdf::form_choice_fields()))
            .expect("write fixture");

        fill_to(
            &source,
            &target,
            &[FillValue {
                name: "many".to_string(),
                value: "charlie".to_string(),
            }],
            |path| path.exists(),
        )
        .expect("the choice write succeeds");

        let readback = open(&target).expect("readback");
        let many = readback.field("many").expect("many");
        assert_eq!(many.value.as_deref(), Some("charlie"));
        assert_eq!(
            many.selected_indices,
            vec![2],
            "/I must move with /V, or a viewer highlights the old row"
        );
    }

    /// A radio group's write must set `/V` on the parent and `/AS` on the matching kid only.
    ///
    /// Setting `/AS` on both kids, or on the wrong one, produces a group where the tick is under
    /// the option the user did not pick.
    #[test]
    fn a_radio_write_sets_the_state_on_the_matching_kid_only() {
        let dir = tempfile::tempdir().expect("temp dir");
        let source = dir.path().join("source.pdf");
        let target = dir.path().join("filled.pdf");
        std::fs::write(&source, testpdf::bytes(&testpdf::form_radio_group()))
            .expect("write fixture");

        fill_to(
            &source,
            &target,
            &[FillValue {
                name: "color".to_string(),
                value: "blue".to_string(),
            }],
            |path| path.exists(),
        )
        .expect("the radio write succeeds");

        let document = Document::load(&target).expect("reopen");
        let mut states = Vec::new();
        for (_, object) in document.objects.iter() {
            if let Ok(dictionary) = object.as_dict() {
                if dictionary
                    .get(b"Subtype")
                    .and_then(Object::as_name)
                    .map(|name| name == b"Widget")
                    .unwrap_or(false)
                {
                    let state = dictionary
                        .get(b"AS")
                        .and_then(Object::as_name)
                        .map(|name| String::from_utf8_lossy(name).to_string())
                        .unwrap_or_else(|_| "<none>".to_string());
                    states.push((dictionary.get(b"Rect").is_ok(), state));
                }
            }
        }
        let blue = states.iter().filter(|(_, state)| state == "blue").count();
        let red = states.iter().filter(|(_, state)| state == "red").count();
        assert_eq!(blue, 1, "exactly the blue kid is on: {states:?}");
        assert_eq!(red, 0, "the red kid must stay Off: {states:?}");
    }

    /// `/NeedAppearances` has to be set on the *saved* file, or a viewer draws stale ink.
    #[test]
    fn a_fill_sets_need_appearances_on_the_saved_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let source = dir.path().join("source.pdf");
        let target = dir.path().join("filled.pdf");
        std::fs::write(&source, testpdf::bytes(&testpdf::form_text_fields()))
            .expect("write fixture");

        fill_to(
            &source,
            &target,
            &[FillValue {
                name: "given".to_string(),
                value: "Ada".to_string(),
            }],
            |path| path.exists(),
        )
        .expect("fill");

        let document = Document::load(&target).expect("reopen");
        let catalog = document.catalog().expect("catalog");
        let form = catalog
            .get(b"AcroForm")
            .ok()
            .and_then(|form| match form {
                Object::Reference(id) => document.get_object(*id).ok(),
                other => Some(other),
            })
            .and_then(|form| form.as_dict().ok())
            .expect("the form survives the append");

        assert_eq!(
            form.get(b"NeedAppearances").ok(),
            Some(&Object::Boolean(true)),
            "without this a viewer trusts the stale /AP stream and shows the old value"
        );
        assert!(
            form.get(b"Fields").is_ok(),
            "the form's /Fields must survive: replacing /AcroForm wholesale would orphan every field"
        );
    }

    /// I-F1 has to fail loudly when the file does not carry the value — the exact defect that
    /// forced this module into existence.
    ///
    /// Built by handing the verifier a write whose expectation the readback cannot meet, which is
    /// the shape a silently-ignored write takes: the fill "succeeds" and the field still reads the
    /// old value. If this branch ever stops refusing, a user sees "Filled" over a document that did
    /// not change.
    #[test]
    fn a_write_the_saved_file_does_not_carry_is_refused_rather_than_reported_as_filled() {
        let readback = open_fixture(fixture_bytes(testpdf::form_checkbox_on()));
        let field_id = readback
            .locations
            .get("agree")
            .expect("the fixture's field is located")
            .field_id;

        // What the caller asked for versus what the file actually holds. `/On` is the state the
        // fixture draws; asking the verifier to expect `/Yes` is the disagreement under test.
        let write = PlannedWrite {
            name: "agree".to_string(),
            kind: WriteKind::Button("Yes".to_string()),
            expected: Expected::Button("Yes".to_string()),
            field_id,
            widget_ids: vec![field_id],
        };

        let error = verify_writes(&readback, std::slice::from_ref(&write))
            .expect_err("a value the file does not carry must not read back as success");
        assert_eq!(
            error.code(),
            "FORM_FILL_DID_NOT_PERSIST",
            "the refusal must name itself so the UI can say the fill did not stick"
        );
        assert!(
            error.to_string().contains("agree"),
            "the message must name the field: {error}"
        );
        assert!(
            error.to_string().contains("Off"),
            "the message must quote what the field actually reads, so a user can see the file \
             disagreed with the write: {error}"
        );

        // The same write, expecting what the file really holds, must pass. Without this the test
        // above would be satisfied by a verifier that refuses everything.
        let matching = PlannedWrite {
            name: "agree".to_string(),
            kind: WriteKind::Button("Off".to_string()),
            expected: Expected::Button("Off".to_string()),
            field_id,
            widget_ids: vec![field_id],
        };
        verify_writes(&readback, std::slice::from_ref(&matching))
            .expect("a write the file does carry must verify");
    }

    /// A write naming a field the readback does not have is also a non-persist, not a silent pass.
    #[test]
    fn a_write_for_a_field_missing_from_the_saved_file_is_refused() {
        let readback = open_fixture(fixture_bytes(testpdf::form_text_fields()));
        let field_id = readback
            .locations
            .get("given")
            .expect("the fixture's field is located")
            .field_id;
        let write = PlannedWrite {
            name: "vanished".to_string(),
            kind: WriteKind::Text("x".to_string()),
            expected: Expected::Text("x".to_string()),
            field_id,
            widget_ids: vec![field_id],
        };
        let error = verify_writes(&readback, std::slice::from_ref(&write))
            .expect_err("a missing field is not a persisted fill");
        assert_eq!(error.code(), "FORM_FILL_DID_NOT_PERSIST");
    }

    /// A form document certified at `level`, in the shape `verify::declared_level` reads: a catalog
    /// `/Perms /DocMDP` entry, a `/Type /Sig` dictionary, and `/Reference` naming a
    /// `/TransformParams` dictionary whose `/P` is the level.
    ///
    /// Built here rather than added to `testpdf` because only this test needs it, and a fixture
    /// builder nothing else calls is a second thing to keep honest.
    fn certified_form(level: i64) -> Vec<u8> {
        let mut document = testpdf::form_checkbox_yes();
        let parameters = document.add_object(dictionary! { "P" => level });
        let reference = document.add_object(dictionary! {
            "TransformMethod" => Object::Name(b"DocMDP".to_vec()),
            "TransformParams" => Object::Reference(parameters),
        });
        let signature = document.add_object(dictionary! {
            "Type" => Object::Name(b"Sig".to_vec()),
            "Filter" => Object::Name(b"Adobe.PPKLite".to_vec()),
            "Reference" => Object::Array(vec![Object::Reference(reference)]),
            "Contents" => Object::string_literal(vec![0u8; 8]),
        });
        let catalog_id = document
            .trailer
            .get(b"Root")
            .ok()
            .and_then(|root| root.as_reference().ok())
            .expect("the document has a /Root");
        let catalog = document
            .get_object_mut(catalog_id)
            .and_then(|object| object.as_dict_mut())
            .expect("a catalog dictionary");
        catalog.set(
            "Perms",
            dictionary! { "DocMDP" => Object::Reference(signature) },
        );
        testpdf::bytes(&document)
    }

    /// D-F7's ruling, as a test: form fill is permitted on a document certified at `P=2` and `P=3`,
    /// and refused at `P=1` with the level named.
    ///
    /// The `P=1` case is the one that matters, and it is asserted by *code* rather than by message
    /// text so a reworded message cannot make it pass. It also checks no file was produced, because
    /// a gate that refuses after the write has already told the user their fill worked.
    #[test]
    fn the_certification_gate_refuses_a_p1_fill_and_permits_p2_and_p3() {
        for level in [2i64, 3] {
            let source_bytes = certified_form(level);
            // Guard the guard: if `certified_form` stopped producing a readable level, the
            // permissive rows below would pass for the wrong reason.
            assert_eq!(
                crate::editor::signature::verify::certification_level(&source_bytes),
                crate::editor::signature::editpolicy::CertificationLevel::from_number(level as u8),
                "the P={level} fixture must actually declare its level"
            );

            let dir = tempfile::tempdir().expect("temp dir");
            let source = dir.path().join("source.pdf");
            let target = dir.path().join("filled.pdf");
            std::fs::write(&source, &source_bytes).expect("write fixture");

            fill_to(
                &source,
                &target,
                &[FillValue {
                    name: "agree".to_string(),
                    value: "Yes".to_string(),
                }],
                |path| path.exists(),
            )
            .unwrap_or_else(|error| {
                panic!("P={level} permits form fill per the 2026-11-14 ruling, but got: {error}")
            });
            assert!(target.exists(), "P={level} must produce the filled file");
        }

        let source_bytes = certified_form(1);
        assert_eq!(
            crate::editor::signature::verify::certification_level(&source_bytes),
            crate::editor::signature::editpolicy::CertificationLevel::from_number(1),
            "the P=1 fixture must actually declare its level"
        );

        let dir = tempfile::tempdir().expect("temp dir");
        let source = dir.path().join("source.pdf");
        let target = dir.path().join("filled.pdf");
        std::fs::write(&source, &source_bytes).expect("write fixture");

        let error = fill_to(
            &source,
            &target,
            &[FillValue {
                name: "agree".to_string(),
                value: "Yes".to_string(),
            }],
            |path| path.exists(),
        )
        .expect_err("P=1 forbids every change after certification but a further signature");

        assert_eq!(error.code(), "CERTIFICATION_REFUSES_EDIT");
        assert!(
            error.to_string().contains('1'),
            "the refusal must name the level, or the user cannot tell a P=1 refusal from a P=2 one: \
             {error}"
        );
        assert!(
            !target.exists(),
            "a certified refusal must leave no file: the gate runs before the write, and this is how \
             that ordering is proven rather than asserted"
        );

        // Reading is not filling: a P=1 document must still open and list its fields, or the gate
        // has turned a certified document into an unopenable one.
        let form = open(&source).expect("a certified document still opens");
        assert!(
            form.field("agree").is_some(),
            "reading a P=1 document's fields is not an edit and must stay possible"
        );
    }

    /// Counts dark pixels inside the checkbox's widget rectangle, `(x, y, w, h)` in page points at
    /// scale 1.0. The rectangle is `[72, 700, 86, 714]` from `testpdf::checkbox_at`, and PDF page
    /// space has its origin at the bottom left while image rows start at the top, so the row range is
    /// flipped. Two points of inset keep the widget's own border out of the count: the border is drawn
    /// the same whether the box is ticked or not, and including it would dilute the very difference
    /// being measured.
    fn dark_pixels_in_widget(png: &[u8], scale: f32) -> usize {
        let image = image::load_from_memory(png)
            .expect("render_page_at returns an encoded image")
            .to_luma8();
        let (width, height) = image.dimensions();

        // Two points of inset keep the widget's own border out: the border is drawn the same whether
        // the box is ticked or not, and including it would swamp a small tick.
        let inset = 2.0 * scale;
        let left = ((72.0 * scale) + inset) as u32;
        let right = ((86.0 * scale) - inset) as u32;
        let bottom = ((700.0 * scale) + inset) as u32;
        let top = ((714.0 * scale) - inset) as u32;

        let mut dark = 0;
        for y in bottom..top.min(height) {
            // PDF space has its origin bottom-left and image rows start at the top.
            let row = height - 1 - y;
            for x in left..right.min(width) {
                if image.get_pixel(x, row).0[0] < 128 {
                    dark += 1;
                }
            }
        }
        dark
    }

    /// W4's pixel claim, and the reason it cannot be replaced by a value read-back: LibreOffice sets
    /// `/NeedAppearances true`, so a viewer regenerates the appearance itself and the tick appears
    /// whether or not our writer put anything in `/AP`. The value reading back proves we wrote the
    /// dictionary. Only pixels prove the document *shows* the change.
    ///
    /// The `[ON]` fixture is the case under test because it carries no `/NeedAppearances` for a
    /// viewer to shortcut through: the tick can only come from the appearance stream our writer
    /// selected.
    ///
    /// The before/after comparison is the guard. Asserting only that the filled file has dark pixels
    /// in the widget rectangle would pass on an unticked box, whose border is also dark -- so the test
    /// measures the same rectangle before the fill and requires it to be emptier.
    #[test]
    #[ignore = "requires a real PDFium library; `cargo test -- --include-ignored` after fetching it"]
    fn the_checkbox_ticks_in_a_real_viewer() {
        let dir = tempfile::tempdir().expect("temp dir");
        let source = dir.path().join("on.pdf");
        std::fs::write(&source, testpdf::bytes(&testpdf::form_checkbox_on())).expect("write");

        let filled = dir.path().join("ticked.pdf");
        let outcome = fill_to(
            &source,
            &filled,
            &[FillValue {
                name: "agree".to_string(),
                value: "On".to_string(),
            }],
            |path| path.exists(),
        )
        .expect("a document with no certification fills");

        // At 1.0 the tick measures three dark pixels, which is too small a margin to distinguish a
        // drawn tick from an anti-aliasing difference. At 4.0 it is a region.
        let scale = 4.0;
        let before = crate::provider::PdfProvider::render_page_at(&source, 0, scale)
            .expect("the unfilled source renders");
        let after = crate::provider::PdfProvider::render_page_at(
            &std::path::PathBuf::from(&outcome.path),
            0,
            scale,
        )
        .expect("the filled file renders");

        let unticked = dark_pixels_in_widget(&before.bytes, scale);
        let ticked = dark_pixels_in_widget(&after.bytes, scale);

        // Not "greater than zero": a viewer that draws the widget's border but never the tick scores
        // the same before and after, which is exactly the failure this test exists to catch.
        assert!(
            ticked > unticked,
            "the filled document must draw more ink in the checkbox than the unfilled one, or the \
             tick exists only in the dictionary. before={unticked} after={ticked}"
        );
    }

    /// §5's acceptance sweep: every state spelling the design names, filled end to end, plus the
    /// one real-producer file in the repository.
    ///
    /// This is the row a reviewer reads instead of the eight unit tests. It is deliberately one
    /// test over a table rather than four tests: the claim being made is *uniformity* -- that the
    /// same writer handles `/Yes`, `/On`, `/yes` and LibreOffice's value/state disagreement without
    /// a special case per spelling -- and four separate tests would each pass while a fifth
    /// spelling was handled by a hardcoded branch.
    ///
    /// Each case asserts the three things a fill has to be true of, in the order the invariants
    /// name them: the value persisted (I-F1), the bytes before the append are the original's
    /// (D-F4), and the source file on disk is untouched.
    #[test]
    fn the_acceptance_sweep_fills_every_state_spelling_and_the_real_producer_file() {
        // (label, fixture bytes, field name, the state to write, the state the file must then hold)
        //
        // The third and fourth columns differ for the LibreOffice file and that difference is the
        // point: its `/V` says `Yes` while its `/AP /N` draws `yes`. A writer that took the state
        // name from `/V` would write `/V /Yes` and `/AS /Yes`, and `/AS` would then name a stream
        // that does not exist. Writing `yes` and reading back `yes` proves the name came from where
        // the design says it must.
        let synthetic_yes = fixture_bytes(testpdf::form_checkbox_yes());
        let synthetic_on = fixture_bytes(testpdf::form_checkbox_on());
        let synthetic_lower = fixture_bytes(testpdf::form_checkbox_lowercase_yes());
        let libreoffice = std::fs::read("tests/fixtures/libreoffice-checkbox-form.pdf")
            .expect("the real-producer fixture is committed");

        let cases: [(&str, Vec<u8>, &str, &str, &str); 4] = [
            ("synthetic /Yes", synthetic_yes, "agree", "Yes", "Yes"),
            ("synthetic /On", synthetic_on, "agree", "On", "On"),
            ("synthetic /yes", synthetic_lower, "agree", "yes", "yes"),
            (
                "libreoffice /V Yes with /AP yes",
                libreoffice,
                "agree",
                "yes",
                "yes",
            ),
        ];

        for (label, source_bytes, field, write, expected) in cases {
            let dir = tempfile::tempdir().expect("temp dir");
            let source = dir.path().join("source.pdf");
            let target = dir.path().join("filled.pdf");
            std::fs::write(&source, &source_bytes).expect("write fixture");

            fill_to(
                &source,
                &target,
                &[FillValue {
                    name: field.to_string(),
                    value: write.to_string(),
                }],
                |path| path.exists(),
            )
            .unwrap_or_else(|error| panic!("{label}: fill refused: {error}"));

            // I-F1: the saved file carries the value.
            let readback = open(&target).unwrap_or_else(|error| panic!("{label}: {error}"));
            assert_eq!(
                readback.field(field).and_then(|f| f.value.clone()),
                Some(expected.to_string()),
                "{label}: the saved file must hold {expected:?}"
            );

            // D-F4: the original bytes are revision one, verbatim.
            let written = std::fs::read(&target).expect("read output");
            assert!(
                written.starts_with(&source_bytes),
                "{label}: the fill must append, not rewrite"
            );

            // The source is not the target, and was not touched.
            assert_eq!(
                std::fs::read(&source).expect("read source"),
                source_bytes,
                "{label}: the original file must be unchanged"
            );
        }
    }

    /// The tamper negative: a state name the field's `/AP /N` does not draw is refused even when
    /// another spelling in the same family exists on the file.
    ///
    /// Written against the real-producer file because that is where the trap is sharpest. Its `/V`
    /// says `Yes` and its appearance says `yes`; a writer that accepted `/V`'s spelling would take
    /// `Yes` here and write an `/AS` no stream answers. The refusal must therefore name `yes` as the
    /// legal state, proving the legal set came from `/AP /N` and not from `/V`.
    #[test]
    fn the_tamper_negative_refuses_the_spelling_the_appearance_does_not_draw() {
        let source_bytes = std::fs::read("tests/fixtures/libreoffice-checkbox-form.pdf")
            .expect("the real-producer fixture is committed");
        let form = open_bytes(source_bytes.clone()).expect("the fixture opens");

        let field = form.field("agree").expect("the checkbox is named agree");
        assert_eq!(
            field.value.as_deref(),
            Some("Yes"),
            "the fixture's /V must stay /Yes, or this test stops testing the disagreement"
        );
        assert_eq!(
            field.states,
            vec!["yes".to_string()],
            "the fixture's /AP /N must stay /yes, or this test stops testing the disagreement"
        );

        let dir = tempfile::tempdir().expect("temp dir");
        let source = dir.path().join("source.pdf");
        let target = dir.path().join("filled.pdf");
        std::fs::write(&source, &source_bytes).expect("write fixture");

        let error = fill_to(
            &source,
            &target,
            &[FillValue {
                name: "agree".to_string(),
                // The spelling `/V` uses. Plausible, and wrong: no `/AP /N` key draws it.
                value: "Yes".to_string(),
            }],
            |path| path.exists(),
        )
        .expect_err("the value /V spells is not the state the appearance draws");

        assert_eq!(error.code(), "FORM_FIELD_VALUE_NOT_ALLOWED");
        assert!(
            error.to_string().contains("yes"),
            "the refusal must offer the state the file actually draws, which proves the legal set \
             came from /AP /N rather than /V: {error}"
        );
        assert!(
            !target.exists(),
            "a refusal must leave no file, so the caller can retry knowing nothing changed"
        );

        // And the spelling the appearance does draw is accepted, so this is a distinction the
        // writer makes rather than a blanket refusal of the file.
        fill_to(
            &source,
            &target,
            &[FillValue {
                name: "agree".to_string(),
                value: "yes".to_string(),
            }],
            |path| path.exists(),
        )
        .expect("the state the appearance draws must be accepted");
    }

    #[test]
    fn a_utf16_name_is_decoded_rather_than_left_as_bytes() {
        assert_eq!(decode_text_string(&[0xFE, 0xFF, 0x00, 0x41]), "A");
        assert_eq!(decode_text_string(b"plain"), "plain");
    }
}
