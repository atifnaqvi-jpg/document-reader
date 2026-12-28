use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Pdf,
    Txt,
    Md,
}

impl Format {
    pub fn as_str(self) -> &'static str {
        match self {
            Format::Pdf => "pdf",
            Format::Txt => "txt",
            Format::Md => "md",
        }
    }

    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "pdf" => Some(Format::Pdf),
            "txt" => Some(Format::Txt),
            "md" | "markdown" => Some(Format::Md),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentMeta {
    pub id: String,
    pub title: Option<String>,
    pub author: Option<String>,
    pub pages: Option<u32>,
    pub format: Format,
    /// The file declares `/Encrypt` (P2.4 T7).
    ///
    /// Read from the file itself at import (lopdf's metadata loader reports it without
    /// needing the password), because a PDF with an empty user password still *opens* —
    /// what makes it read-only is the trailer, not whether a prompt was survived. Kept on
    /// the meta so it flattens into [`LibraryEntry`] and the frontend gets the banner from
    /// the ordinary library list, with no extra round trip.
    pub encrypted: bool,
}

/// A library row: `DocumentMeta` plus the bookkeeping the UI needs to show
/// moved/deleted files without a second round trip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryEntry {
    #[serde(flatten)]
    pub meta: DocumentMeta,
    pub path: String,
    pub missing: bool,
    pub added_at: i64,
    pub last_opened_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    pub id: String,
    pub document_id: String,
    pub page: Option<u32>,
    pub offset: Option<u32>,
    pub label: Option<String>,
    pub created_at: i64,
}

/// Where a search hit came from (P2-D5).
///
/// The two live in different FTS5 tables and mean different things to the user:
/// a `Document` hit is the file's own text ("the book says this"), an
/// `Annotation` hit is something the user wrote ("I marked this"). Merging them
/// into one untagged list would make a search for a note the user wrote look
/// like it came from the book.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchOrigin {
    Document,
    Annotation,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub document_id: String,
    pub page: u32,
    pub snippet: String,
    /// Labels the hit as document text or user annotation (P2-D5).
    pub origin: SearchOrigin,
    /// For an annotation hit, the annotation it came from, so the UI can select
    /// or scroll to it. `None` for document hits.
    pub annotation_id: Option<String>,
}

/// How a free-text annotation is anchored (D-A4). The four names are the report's
/// own: a sticky note is `note`, and these are the three that are set *in* the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FreeTextMode {
    /// A framed box that does not grow to fit its text.
    Textbox,
    /// A box with a leader line to the point it refers to.
    Callout,
    /// Text typed anywhere, with no visible box.
    Typewriter,
}

/// A review status, from the report's four plus "no status" (D-A7).
///
/// Stored in the JSON blob rather than in a column (D-A2/D-A7): a status belongs to the
/// annotation's payload, and a column would need a migration and a second write path.
/// `as_str` is what lands in the blob, so these names are a storage format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnnotationStatus {
    /// Triaged as correct: the mark stays and the reviewer agreed with it.
    Accepted,
    /// Triaged as wrong.
    Rejected,
    /// The work the mark asked for is done.
    Completed,
    /// Superseded, or withdrawn by the author.
    Cancelled,
}

impl AnnotationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            AnnotationStatus::Accepted => "accepted",
            AnnotationStatus::Rejected => "rejected",
            AnnotationStatus::Completed => "completed",
            AnnotationStatus::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "accepted" => Some(AnnotationStatus::Accepted),
            "rejected" => Some(AnnotationStatus::Rejected),
            "completed" => Some(AnnotationStatus::Completed),
            "cancelled" => Some(AnnotationStatus::Cancelled),
            _ => None,
        }
    }

    /// The `/State` name for this status (ISO 32000-1 Table 171).
    ///
    /// These four are the **Review** state model's values. `Marked`/`Unmarked` are the
    /// default model's, and a viewer reading `Accepted` under a `Marked` model has a value
    /// it cannot interpret -- so `state_model` is written alongside, and the pair moves
    /// together.
    pub fn state_name(self) -> &'static str {
        match self {
            AnnotationStatus::Accepted => "Accepted",
            AnnotationStatus::Rejected => "Rejected",
            AnnotationStatus::Completed => "Completed",
            AnnotationStatus::Cancelled => "Cancelled",
        }
    }
}

/// Tools a user can place on a page (P2-D4). `atype` in the database is the
/// serialised form of this enum, so adding a tool never needs a migration --
/// only the JSON blob's `v` may need to grow (see [`Annotation::data`]).
///
/// `Serialize`/`Deserialize` are written by hand to emit a **string**. A derived
/// implementation is only a string for the unit variants: `FreeText(FreeTextMode)`
/// is a newtype and `Line { arrow }` a struct, so serde's default is externally
/// tagged -- `{"freetext":"textbox"}` and `{"line":{"arrow":false}}`. That object
/// reached the IPC boundary as `Annotation.kind`, which the UI renders as a JSX
/// child, and React threw "objects are not valid as a React child" (D10 catch,
/// 2026-11-24). The wire form is now the same string `as_str` writes to `atype`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationKind {
    Highlight,
    Underline,
    Strikeout,
    /// P3.1 (D-A1): a wavy underline. Same `/QuadPoints` geometry as `underline`.
    Squiggly,
    Note,
    /// P3.1 (D-A4): any of the three in-page text tools; the mode picks the dictionary
    /// subtype and whether an appearance stream is written (D-A8).
    FreeText(FreeTextMode),
    Ink,
    /// P3.1 (D-A4): a straight line, or the same line with a head at its second end.
    Line {
        arrow: bool,
    },
    /// P3.1 (D-A4): the old `shape` name, which `parse` aliases here on read.
    Rect,
    Oval,
    /// P3.12.1: an image placed from Fill & Sign (or any image annotation). Its blob carries a
    /// `rect` and a base64 PNG/JPEG payload; the writer decodes it into an image XObject.
    Image,
}

impl AnnotationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AnnotationKind::Highlight => "highlight",
            AnnotationKind::Underline => "underline",
            AnnotationKind::Strikeout => "strikeout",
            AnnotationKind::Squiggly => "squiggly",
            AnnotationKind::Note => "note",
            AnnotationKind::FreeText(FreeTextMode::Textbox) => "textbox",
            AnnotationKind::FreeText(FreeTextMode::Callout) => "callout",
            AnnotationKind::FreeText(FreeTextMode::Typewriter) => "typewriter",
            AnnotationKind::Ink => "ink",
            AnnotationKind::Line { arrow: false } => "line",
            AnnotationKind::Line { arrow: true } => "arrow",
            AnnotationKind::Rect => "rect",
            AnnotationKind::Oval => "oval",
            AnnotationKind::Image => "image",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "highlight" => Some(AnnotationKind::Highlight),
            "underline" => Some(AnnotationKind::Underline),
            "strikeout" => Some(AnnotationKind::Strikeout),
            "squiggly" => Some(AnnotationKind::Squiggly),
            "note" => Some(AnnotationKind::Note),
            "textbox" => Some(AnnotationKind::FreeText(FreeTextMode::Textbox)),
            "callout" => Some(AnnotationKind::FreeText(FreeTextMode::Callout)),
            "typewriter" => Some(AnnotationKind::FreeText(FreeTextMode::Typewriter)),
            "ink" => Some(AnnotationKind::Ink),
            "line" => Some(AnnotationKind::Line { arrow: false }),
            "arrow" => Some(AnnotationKind::Line { arrow: true }),
            "rect" => Some(AnnotationKind::Rect),
            "oval" => Some(AnnotationKind::Oval),
            "image" => Some(AnnotationKind::Image),
            // D-A4: `shape` is retired as a *name*, not as a row. Rows written by a build
            // before P3.1 say `shape`; they become `rect` here, on read, so no DB migration
            // is needed and a downgrade still finds rows it understands.
            "shape" => Some(AnnotationKind::Rect),
            _ => None,
        }
    }
}

/// The wire form is a string, so `Annotation.kind` crosses IPC as the same
/// value the UI's `AnnotationKind` union already names. Serialising by hand
/// rather than deriving is what keeps `FreeText` and `Line` from becoming objects.
impl Serialize for AnnotationKind {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for AnnotationKind {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        AnnotationKind::parse(&name).ok_or_else(|| {
            serde::de::Error::custom(format!(
                "unknown annotation kind {name:?}; expected one of the names `as_str` writes"
            ))
        })
    }
}

/// A user annotation on a page (P2-D4).
///
/// `data` is a schema-versioned JSON blob rather than typed columns: each tool
/// has a different geometry (a highlight is rectangles, ink is a polyline, a note
/// is a point plus text), and a blob lets a new tool ship without a table
/// migration. `v` inside the blob handles shape changes within a tool.
///
/// `text` is denormalised out of `data` on purpose: it is what the FTS5 index
/// needs (P2-D5), and extracting it in SQL would mean parsing JSON in queries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Annotation {
    pub id: String,
    pub document_id: String,
    pub page: u32,
    pub kind: AnnotationKind,
    pub data: String,
    pub text: Option<String>,
    pub created_at: i64,
    pub modified_at: i64,
}

/// How a redaction mark came to exist (P3.2 D-RD1/D-RD6).
///
/// Kept distinct rather than folded into one "mark" because the two are read back differently: a
/// `rect` mark is exactly the rectangle the user dragged, while a `pattern` mark exists only so the
/// mark list can say *what text* it was looking for. The rectangle is authoritative in both cases;
/// `pattern` is display data and is never re-run at apply time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RedactionKind {
    /// Dragged by the user.
    Rect,
    /// Produced by search-and-redact.
    Pattern,
}

impl RedactionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            RedactionKind::Rect => "rect",
            RedactionKind::Pattern => "pattern",
        }
    }
}

impl std::str::FromStr for RedactionKind {
    type Err = String;

    /// The stored spelling back to a variant. An unknown value is an error rather than a default:
    /// falling back to `Rect` would silently relabel a pattern mark and lose the user's own record
    /// of what they searched for.
    ///
    /// Written as the trait rather than an inherent `from_str` so the call site cannot be confused
    /// with `str::parse`, and so the conversion is discoverable where Rust users look for one.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "rect" => Ok(RedactionKind::Rect),
            "pattern" => Ok(RedactionKind::Pattern),
            other => Err(format!("unknown redaction kind {other:?}")),
        }
    }
}

/// One pending redaction mark (P3.2 D-RD1).
///
/// Working state, not document content: it lives in the DB and is cleared when apply writes the
/// output. `rect` is stored as the normalised `x0,y0,x1,y1` string the design's §5 names, in page
/// points with the origin bottom-left — the same space `editor::redact::Rect` uses, so the value
/// read back here is the value handed to `apply_redactions` with no conversion in between.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactionMark {
    pub id: String,
    pub document_id: String,
    pub page: u32,
    pub kind: RedactionKind,
    /// Normalised `x0,y0,x1,y1`, page points.
    pub rect: String,
    /// The search text, for `pattern` marks only. Display data.
    pub pattern: Option<String>,
    pub created_at: i64,
}

/// P3.13.1: the alternatives a `fits-width` refusal offers the user.
///
/// Carried with the refusal rather than recomputed in the UI: the measured widths and the
/// font metrics are the backend's, and the frontend must not second-guess them with
/// arithmetic of its own. A `None` field means that alternative would not fit acceptably
/// (below the readable floor), so the message and the buttons omit it rather than offer a
/// route the write path will refuse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextOverflowAlternatives {
    /// Horizontal-scale percentage (`Tz`) at which the replacement fits its available width,
    /// when the resulting scale is at or above the readable floor (P3.13.1).
    pub shrink_percent: Option<f32>,
    /// Reduced point size at which the replacement fits, when it is at or above the readable
    /// floor (P3.13.1).
    pub font_size: Option<f32>,
    /// Whether a following line exists below the edited run, so "extend onto the following
    /// line" can be offered. The multi-line growth itself is P3.13.2.
    pub following_line: bool,
}

/// A rendered page as it crosses to the frontend (P1-D2): encoded pixel bytes plus
/// dimensions, so the UI can size its container without a second round trip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderedPage {
    /// Base64-encoded PNG, not a raw byte array. Tauri serialises `Vec<u8>` as a JSON
    /// array of numbers, which turns a 200 KB PNG into ~800 KB of IPC payload plus
    /// parse cost; base64 costs ~33% and the frontend can build a `data:` URL directly.
    pub bytes: String,
    /// Pixels.
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("file not found: {0}")]
    FileNotFound(String),
    #[error("unsupported format: {0}")]
    UnsupportedFormat(String),
    #[error("not a readable text file: {0}")]
    NotText(String),
    #[error("pdfium library unavailable: {0}")]
    PdfiumUnavailable(String),
    #[error("page rendering is available in a later phase")]
    RenderUnavailable,
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    /// The document is password-protected and was opened read-only (P2.4 T7). Every
    /// editing command refuses with this while the document stays as it is; the only
    /// way to an editable file is the explicit "Decrypt a copy" action (T8).
    #[error(
        "this document is password-protected and was opened read-only; use \"Decrypt a copy\" to edit a copy"
    )]
    EncryptedReadOnly,
    /// The password supplied for a protected PDF was not accepted (P2.4 F7/F8).
    #[error("the password did not unlock this document")]
    WrongPassword,
    /// Opening needs a password the app does not hold yet, or the one it holds was refused.
    ///
    /// Distinct from [`WrongPassword`](Self::WrongPassword) because the two call for different
    /// UI: this one means *ask*, and that one means *the answer was wrong, ask again*. Both
    /// deliberately carry no PDFium detail -- `PdfiumLibraryInternalError(PasswordError)`
    /// reached the user as a banner and named nothing they could act on.
    #[error("this document is password-protected; enter its password to open it")]
    PasswordRequired,
    /// A Stage-1 admissibility gate refused the run (P2.4 T3). The string *names the
    /// violated gate* and, for the width gate, quotes both measured widths — a refusal
    /// that does not say why is indistinguishable from a bug.
    #[error("{0}")]
    TextRunNotEditable(String),
    /// P3.13.1: the `fits-width` gate refused the edit, and the ways forward are carried
    /// alongside the sentence so the UI can offer them without guessing.
    ///
    /// The same error **code** as [`TextRunNotEditable`](Self::TextRunNotEditable): the
    /// frontend's text-edit error set is keyed on that code, and this is the same gate
    /// refusing. `alternatives` travels as an extra field, so a client that ignores it
    /// still reads the ordinary refusal.
    #[error("{message}")]
    TextRunFitsWidth {
        /// The gate's own sentence, naming the gate and both measured widths.
        message: String,
        /// What the user can choose to make the replacement fit.
        alternatives: TextOverflowAlternatives,
    },
    /// A redaction could not be applied with the certainty D-RD3 requires, so it stopped
    /// rather than removing less than the user marked and reporting success. The string names
    /// the part of the document this build could not account for.
    #[error("this redaction could not be completed: {0}")]
    RedactionIncomplete(String),
    /// Stage 2 (T11/T13): the replacement needs glyphs that neither the run's original
    /// font nor any standard-14 substitute can supply, and the shipped bundle genuinely
    /// lacks them. Permanent within this build: changing the substitution setting will not
    /// help, only a different font or a shorter range will.
    #[error(
        "the replacement needs glyphs that neither this run's font nor a standard font can \
         supply; choose a different font, select a narrower range, or use the annotation \
         tools to add a note"
    )]
    GlyphsNotCoverable,
    /// MECH-B (P2.7.6): the glyph **is** in a bundled face, but the subset could not be
    /// built. Deliberately a different code from `GlyphsNotCoverable`: this one is our bug,
    /// not a limitation of the shipped faces, and telling the user to "choose a different
    /// font" would send them after a problem they cannot fix.
    ///
    /// The parenthetical detail is the builder's own reason. It is included because this code
    /// means "our bug": a report that cannot say *what* failed costs a second round trip, and
    /// the user-facing sentence above it already states the remedy.
    #[error(
        "the glyphs for this replacement exist in the bundled font, but the font subset \
         could not be built; this is a defect in this build -- retry once, and report it if \
         it happens again ({0})"
    )]
    SubsetBuildFailed(String),
    /// P2.7.7: the run's own CIDs cannot be matched to glyphs this writer can place.
    ///
    /// A **permanent fact about the document**, unlike `CID_SUBSET_BUILD_FAILED`: a
    /// `/CIDToGIDMap` that is not `/Identity`, or a correspondence that puts a character
    /// somewhere the source program draws from a different glyph. Retrying, updating, or
    /// re-running the same edit on the same file changes nothing. The remedy is in the name.
    #[error(
        "this run's font maps characters to glyphs in a way this editor cannot extend ({0}); \
         choose a different font for this text, or use the annotation tools to add a note"
    )]
    CidMappingUnsupported(String),

    /// P2.7.7: the bundled face covers the characters, but the CID subset could not be built.
    ///
    /// **Temporary — our bug**, and separate from `SUBSET_BUILD_FAILED` because the two
    /// builders fail for different reasons. Remedy: report it.
    #[error(
        "this editor could not build the font this text needs ({0}); this is a defect in the \
         editor, not in your document, so please report it"
    )]
    CidSubsetBuildFailed(String),
    /// Stage 2 (O-ST2-4): the user turned substitution off, and the original font cannot
    /// set the replacement. Refused rather than substituting, per the toggle's contract.
    #[error(
        "this run's font does not contain the glyphs the replacement needs, and substitution \
         is turned off; select a narrower range, or use the annotation tools to add a note"
    )]
    SubstituteRefused,
    /// The lopdf run no longer matches the run the user picked (P2.4 T4): the file
    /// changed under the editor, so writing would land the text in the wrong place.
    #[error("this text changed since it was selected; reopen the page and try again")]
    TextRunMismatch,
    /// A page's decoded content exceeded the processing cap (P2.4 T3e / F3).
    #[error("this page's content is too large to edit safely")]
    ContentTooLarge,
    /// P3.2 D-SG5: the PFX opened with the wrong password, **or** the archive is damaged.
    ///
    /// Deliberately one code for both, because the PKCS#12 MAC cannot tell them apart: a wrong
    /// password and a corrupted file both make the MAC disagree. Offering the user a single
    /// sentence naming both possibilities is honest; splitting it would be a guess dressed as a
    /// diagnosis, and telling them "the file is corrupt" when they mistyped is the worse guess.
    #[error(
        "the password did not open this keystore, or the keystore file is damaged; check the \
         password and try again"
    )]
    PfxPasswordOrDamaged,
    /// P3.2 D-SG5: the file is not a PFX this build can read, and the password is not the issue.
    ///
    /// The detail is the reader's own reason, included because "not a keystore" without it leaves
    /// the user with no next step; the sentence above it already states the remedy.
    #[error(
        "this file is not a keystore this editor can read ({0}); choose a PFX/PKCS#12 file \
         exported from your certificate manager"
    )]
    PfxInvalid(String),
    /// P3.2 D-SG5: the platform certificate store could not be read, or does not exist here.
    ///
    /// Distinct from "the store opened and holds nothing", which is a fact about the user's
    /// machine rather than a limitation of this build. Collapsing the two would render an
    /// unsupported platform as "you have no signing certificates", which is a false statement the
    /// user cannot act on.
    #[error("the certificate store is not available: {0}")]
    CertificateStoreUnavailable(String),
    /// P3.2 D-SG4: a certificate's bytes could not be parsed, so it cannot be described or offered.
    ///
    /// The certificate is reported with this reason rather than dropped (see `Skipped`): a
    /// certificate that silently disappears from a picker is indistinguishable from one that was
    /// never installed.
    #[error("this certificate could not be read ({0})")]
    CertificateUnreadable(String),
    /// P3.2 D-SG1: the CMS `SignedData` could not be constructed.
    ///
    /// Distinct from a bad key or certificate, which have their own variants: this one means the
    /// inputs were usable and the builder still refused, which is a defect rather than a user
    /// mistake. Collapsing it into `Other` would lose that distinction in the frontend.
    #[error("the signature could not be built ({0})")]
    SignatureBuildFailed(String),
    /// P3.2 I-SG5: the document is certified at a level that forbids this edit.
    ///
    /// A refusal, not a failure: the edit was understood and deliberately not performed, and the
    /// file on disk is untouched. The sentence names the edit **and** the level, because "this
    /// document cannot be changed" leaves the user with no way to tell a `P=1` restriction from a
    /// damaged file or a bug — and the level is the thing they would have to change to proceed.
    ///
    /// `level` is the `/P` number, so the message reads `P=2` rather than the prose name: the level
    /// is also what the signature badge shows, and two spellings of the same fact drift.
    #[error(
        "this document is certified at P={level}, which does not permit {edit}; the signature \
         would no longer be valid. Save a copy without the certification to make this change"
    )]
    CertificationRefusesEdit {
        /// What the caller tried to do, as a short noun phrase.
        edit: &'static str,
        /// The declared `/P` level.
        level: u8,
    },
    /// P3.3 W6 (I-F4): the field the caller named exists but is marked read-only.
    ///
    /// A refusal, not a failure, and separate from `FormFieldNotFound` on purpose: "I cannot change
    /// this" and "there is no such field" call for different UI, and a caller that received one for
    /// the other would either show a phantom field or retry a write that can never succeed.
    #[error("the form field \"{name}\" is read-only in this document and cannot be filled")]
    FormFieldReadOnly {
        /// The field's fully qualified name, as the document spells it.
        name: String,
    },
    /// P3.3 W6: no field by this name exists in the document's `/AcroForm`.
    ///
    /// Named rather than boolean because I-F2 forbids inventing a field: the caller asked to write
    /// a name the document does not carry, and the refusal has to say which name so the user can
    /// see the mismatch instead of watching a silent no-op.
    #[error("this document has no form field named \"{name}\"")]
    FormFieldNotFound {
        /// What the caller asked to fill.
        name: String,
    },
    /// P3.3 W6: the value is not one this field can legally take.
    ///
    /// Covers a choice value absent from `/Opt` and a button state absent from `/AP /N`. Both are
    /// I-F2 refusals: the legal set is read from the document, and a value outside it would create
    /// a state no appearance stream draws.
    #[error("\"{value}\" is not a value this form field accepts; it accepts: {allowed}")]
    FormFieldValueNotAllowed {
        /// What the caller asked to write.
        value: String,
        /// The legal set, comma-joined, as read from the document.
        allowed: String,
    },
    /// P3.3 W6 (D-F6): the document carries an `/XFA` form, which this build does not fill.
    ///
    /// Refused by name rather than attempted. An XFA form's data lives in the XML packet, not in
    /// the `/AcroForm` fields; writing the AcroForm half produces a file that opens, shows the old
    /// values in every viewer that honours XFA, and looks like a write that silently failed.
    #[error(
        "this document uses an XFA form, which this build cannot fill; its fields live in an XML \
         packet rather than in the PDF form dictionary"
    )]
    XfaFormUnsupported,
    /// P3.3 I-F1: the write reported success but the value did not read back.
    ///
    /// The one error that exists because "no false success" is the phase's first invariant. It is
    /// raised *after* the file was written, by re-opening the saved bytes and reading the field
    /// again — so it means the writer produced a file whose field still carries the old value. The
    /// message says so plainly, because the alternative is a UI that says "Filled" over a document
    /// that did not change.
    #[error(
        "the fill was written but did not stick: field \"{name}\" still reads {found} after \
         saving. The saved file was not accepted; the original is unchanged"
    )]
    FormFillDidNotPersist {
        /// The field the caller filled.
        name: String,
        /// What the field reads after the round trip, quoted for the user.
        found: String,
    },
    /// P3.3 W7 (R7) refusal, retained for the **XFDF** import path: a `.fdf` file handed to the
    /// XFDF parser, refused by name.
    ///
    /// P3.12.5 (design D6) added FDF import beside XFDF, so an FDF file is no longer unsupported
    /// in the product — but it is not XFDF, and the XFDF parser must still refuse it by name with
    /// the FDF import named as the way in, rather than surfacing an XML syntax error.
    #[error(
        "this is an FDF form-data file, not XFDF. Import it through the FDF import instead; the \
         two formats are separate"
    )]
    FdfUnsupported,
    /// P3.3 (D5, ruled 2026-11-15 from a real-world hand-test): the document has no fillable form
    /// fields, so the fill surface refuses instead of opening an empty panel.
    ///
    /// The defect this names was reported against a real German LEA government form whose producer
    /// was Microsoft Excel 2016: it has no `/AcroForm` and no widget annotations, so nothing in it
    /// is fillable and no viewer's form engine can fill it. The refusal is correct — inventing a
    /// field would violate D-F3 (I-F2) — but the *silence* was not: the surface opened and did
    /// nothing, which reads as a broken app rather than as a document with nothing to fill. I-F7
    /// requires a refusal that names its reason, so this is a first-class error rather than an
    /// empty field list the caller has to interpret.
    ///
    /// Covers both shapes it was written for: no `/AcroForm` at all (a flat document), and an
    /// `/AcroForm` whose `/Fields` contributes no fillable widget. The message says "no fillable
    /// form fields" rather than "no fields" because the second case can have a `/Fields` array whose
    /// entries this build cannot place.
    ///
    /// It names no alternative feature. That is deliberate: at the time of writing there is no
    /// shipping path that types onto a flat page, and a refusal that points at a capability the app
    /// does not have is a worse lie than one that stops at the fact.
    #[error(
        "this document has no fillable form fields — it is a flat PDF with no form to fill, so \
         there is nothing this app can fill in it"
    )]
    NoFillableFormFields,
    /// P3.4 D-O1 (ruled Q1): the compress was understood and deliberately not performed, because
    /// the document's signature reads as `Intact` and compressing it would destroy that signature.
    ///
    /// A **refusal**, not a failure, and it carries the finished user-facing sentence rather than a
    /// detail string: the design's acceptance row 11 asserts the words the user reads -- the signer's
    /// name and both honest choices -- so the sentence is built once, in
    /// [`crate::editor::compress::intact_refusal`], and carried verbatim to the UI. A refactor that
    /// replaced this with a generic message would pass a "does it refuse?" test and fail the user.
    #[error("{0}")]
    CompressRefusedSignature(String),
    /// P3.4 D-O3: the bundled compress engine could not be started, or is not there.
    ///
    /// Separate from [`Self::CompressFailed`] because the two call for different UI: this one means
    /// "this build cannot compress anything on this machine" -- an installation defect the user can
    /// act on by reinstalling -- while a failure means qpdf ran and refused this particular file.
    /// Collapsing them would tell a user with a broken install to try a different document.
    #[error("the compress engine is unavailable: {0}")]
    CompressUnavailable(String),
    /// P3.4 D-O4: the compress engine ran and failed, or produced something unusable.
    ///
    /// The detail is qpdf's own stderr, quoted. It is included because "compression failed" without
    /// it leaves the user with nothing to act on, and because the measured `/Pages`-loop failure
    /// produces a specific message that a support report is worth having verbatim.
    #[error("compression failed: {0}")]
    CompressFailed(String),
    /// P3.4 D-O3: the compress engine exceeded the editor's deadline and was killed.
    ///
    /// A distinct code because the file was not at fault: retrying the same document may succeed on
    /// a less loaded machine, whereas a `CompressFailed` on the same input will fail again.
    #[error("{0}")]
    CompressTimedOut(String),
    /// A P3.5 D-C5: the bundled OCR engine (tesseract) could not be started, or is not there.
    ///
    /// **The whole reason this variant exists as a distinct code.** Without it a missing binary
    /// would have to be reported as an ordinary extraction failure, and the user would see a page
    /// with "no searchable text" — which is *also* what a genuinely blank scan says. That collapse
    /// is the D17 defect one phase over: a broken bundle that looks like a working feature. So a
    /// missing engine is "this build cannot recognise anything on this machine, reinstall", and a
    /// page that recognised nothing is `Ok(None)`, and the two never share a code path.
    #[error("the OCR engine is unavailable: {0}")]
    OcrUnavailable(String),
    /// P3.5 D-C5 (ruled Q3): the requested language pack is not bundled.
    ///
    /// Separate from [`Self::OcrUnavailable`] because the two call for different UI: a missing
    /// *engine* is a broken install, while a missing *language* is a document this build cannot
    /// read, and the ruling is explicit that this must be said plainly — a user whose document is
    /// in an unbundled language must not conclude that search is broken.
    #[error("no OCR language pack is bundled for \"{0}\"; this build recognises English only")]
    OcrLanguageUnavailable(String),
    /// P3.5: the OCR engine ran and could not be understood, or produced nothing usable.
    ///
    /// The detail is the engine's own stderr or the parse failure. Distinguishing this from
    /// [`Self::OcrUnavailable`] is what lets the index record a *failed page* (and carry on) rather
    /// than deciding the whole build is broken on one unreadable page.
    #[error("text recognition failed: {0}")]
    OcrFailed(String),
    #[error("{0}")]
    Other(String),
}

impl AppError {
    /// Stable, machine-readable identifier sent to the frontend.
    pub fn code(&self) -> &'static str {
        match self {
            AppError::FileNotFound(_) => "FILE_NOT_FOUND",
            AppError::UnsupportedFormat(_) => "UNSUPPORTED_FORMAT",
            AppError::NotText(_) => "NOT_TEXT",
            AppError::PdfiumUnavailable(_) => "PDFIUM_UNAVAILABLE",
            AppError::RenderUnavailable => "RENDER_UNAVAILABLE",
            AppError::Db(_) => "DB_ERROR",
            AppError::EncryptedReadOnly => "ENCRYPTED_READ_ONLY",
            AppError::WrongPassword => "WRONG_PASSWORD",
            AppError::PasswordRequired => "PASSWORD_REQUIRED",
            AppError::TextRunNotEditable(_) => "TEXT_RUN_NOT_EDITABLE",
            AppError::TextRunFitsWidth { .. } => "TEXT_RUN_NOT_EDITABLE",
            AppError::RedactionIncomplete(_) => "REDACTION_INCOMPLETE",
            AppError::GlyphsNotCoverable => "GLYPHS_NOT_COVERABLE",
            AppError::SubsetBuildFailed(_) => "SUBSET_BUILD_FAILED",
            AppError::CidMappingUnsupported(_) => "CID_MAPPING_UNSUPPORTED",
            AppError::CidSubsetBuildFailed(_) => "CID_SUBSET_BUILD_FAILED",
            AppError::SubstituteRefused => "SUBSTITUTE_REFUSED",
            AppError::TextRunMismatch => "TEXT_RUN_MISMATCH",
            AppError::ContentTooLarge => "CONTENT_TOO_LARGE",
            AppError::PfxPasswordOrDamaged => "PFX_PASSWORD_OR_DAMAGED",
            AppError::PfxInvalid(_) => "PFX_INVALID",
            AppError::CertificateStoreUnavailable(_) => "CERTIFICATE_STORE_UNAVAILABLE",
            AppError::CertificateUnreadable(_) => "CERTIFICATE_UNREADABLE",
            AppError::SignatureBuildFailed(_) => "SIGNATURE_BUILD_FAILED",
            AppError::CertificationRefusesEdit { .. } => "CERTIFICATION_REFUSES_EDIT",
            AppError::FormFieldReadOnly { .. } => "FORM_FIELD_READ_ONLY",
            AppError::FormFieldNotFound { .. } => "FORM_FIELD_NOT_FOUND",
            AppError::FormFieldValueNotAllowed { .. } => "FORM_FIELD_VALUE_NOT_ALLOWED",
            AppError::XfaFormUnsupported => "XFA_FORM_UNSUPPORTED",
            AppError::FormFillDidNotPersist { .. } => "FORM_FILL_DID_NOT_PERSIST",
            AppError::FdfUnsupported => "FDF_UNSUPPORTED",
            AppError::NoFillableFormFields => "NO_FILLABLE_FORM_FIELDS",
            AppError::CompressRefusedSignature(_) => "COMPRESS_REFUSED_SIGNATURE",
            AppError::CompressUnavailable(_) => "COMPRESS_UNAVAILABLE",
            AppError::CompressFailed(_) => "COMPRESS_FAILED",
            AppError::CompressTimedOut(_) => "COMPRESS_TIMED_OUT",
            AppError::OcrUnavailable(_) => "OCR_UNAVAILABLE",
            AppError::OcrLanguageUnavailable(_) => "OCR_LANGUAGE_UNAVAILABLE",
            AppError::OcrFailed(_) => "OCR_FAILED",
            AppError::Other(_) => "OTHER",
        }
    }
}

impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        // P3.13.1: a `fits-width` refusal carries its alternatives as an extra field, so the
        // frontend can offer them without re-deriving the widths. Every other error keeps the
        // two-field shape the whole app reads.
        let fields = match self {
            AppError::TextRunFitsWidth { .. } => 3,
            _ => 2,
        };
        let mut state = serializer.serialize_struct("AppError", fields)?;
        state.serialize_field("code", self.code())?;
        state.serialize_field("message", &self.to_string())?;
        if let AppError::TextRunFitsWidth { alternatives, .. } = self {
            state.serialize_field("alternatives", alternatives)?;
        }
        state.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_from_extension_is_case_insensitive() {
        assert_eq!(Format::from_extension("PDF"), Some(Format::Pdf));
        assert_eq!(Format::from_extension("md"), Some(Format::Md));
        assert_eq!(Format::from_extension("MARKDOWN"), Some(Format::Md));
        assert_eq!(Format::from_extension("docx"), None);
    }

    #[test]
    fn format_round_trips_through_str() {
        for format in [Format::Pdf, Format::Txt, Format::Md] {
            assert_eq!(Format::from_extension(format.as_str()), Some(format));
        }
    }

    #[test]
    fn errors_serialize_with_code_and_message() {
        let json = serde_json::to_value(AppError::FileNotFound("/tmp/x.pdf".into())).unwrap();
        assert_eq!(json["code"], "FILE_NOT_FOUND");
        assert_eq!(json["message"], "file not found: /tmp/x.pdf");

        let json = serde_json::to_value(AppError::RenderUnavailable).unwrap();
        assert_eq!(json["code"], "RENDER_UNAVAILABLE");
    }

    #[test]
    fn library_entry_flattens_meta() {
        let entry = LibraryEntry {
            meta: DocumentMeta {
                id: "id".into(),
                title: Some("T".into()),
                author: None,
                pages: Some(3),
                format: Format::Pdf,
                encrypted: false,
            },
            path: "C:/docs/t.pdf".into(),
            missing: false,
            added_at: 1,
            last_opened_at: None,
        };
        let json = serde_json::to_value(entry).unwrap();
        assert_eq!(json["id"], "id");
        assert_eq!(json["format"], "pdf");
        assert_eq!(json["path"], "C:/docs/t.pdf");
    }

    /// D-A4: every kind survives a round trip through its stored name. The database stores
    /// `as_str()`, so a name that cannot be parsed back is a row that silently changes kind
    /// on the next read -- and the palette would offer a tool whose own rows are unrecognisable.
    #[test]
    fn every_annotation_kind_round_trips_through_its_stored_name() {
        let kinds = [
            AnnotationKind::Highlight,
            AnnotationKind::Underline,
            AnnotationKind::Strikeout,
            AnnotationKind::Squiggly,
            AnnotationKind::Note,
            AnnotationKind::FreeText(FreeTextMode::Textbox),
            AnnotationKind::FreeText(FreeTextMode::Callout),
            AnnotationKind::FreeText(FreeTextMode::Typewriter),
            AnnotationKind::Ink,
            AnnotationKind::Line { arrow: false },
            AnnotationKind::Line { arrow: true },
            AnnotationKind::Rect,
            AnnotationKind::Oval,
            AnnotationKind::Image,
        ];
        for kind in kinds {
            assert_eq!(
                AnnotationKind::parse(kind.as_str()),
                Some(kind),
                "`{}` does not parse back to the kind that wrote it",
                kind.as_str()
            );
        }
    }

    /// D-A4: `shape` is retired as a *name*, not as a row. A build before P3.1 wrote `shape`,
    /// and those rows must read as `rect` without a database migration.
    #[test]
    fn the_retired_shape_name_reads_as_rect() {
        assert_eq!(AnnotationKind::parse("shape"), Some(AnnotationKind::Rect));
        assert_ne!(
            AnnotationKind::Rect.as_str(),
            "shape",
            "writing `shape` again would make the alias a two-way door and re-create the old name"
        );
    }

    /// The two line kinds differ only by their arrow, so the distinction has to survive
    /// serialisation or every arrow silently becomes a plain line.
    #[test]
    fn an_arrow_is_not_a_plain_line() {
        assert_ne!(
            AnnotationKind::Line { arrow: false }.as_str(),
            AnnotationKind::Line { arrow: true }.as_str()
        );
    }

    /// Every kind crosses IPC as a JSON **string**, never an object. A derived
    /// `Serialize` emits `{"freetext":"textbox"}` for the newtype variant and
    /// `{"line":{"arrow":false}}` for the struct variant; that object reached a JSX
    /// child in the comment pane and React refused to render it (D10, 2026-11-24).
    /// Asserting the JSON *type* rather than one sample covers every kind, including
    /// the ones added later.
    #[test]
    fn every_kind_serialises_as_a_json_string() {
        for kind in all_kinds() {
            let value = serde_json::to_value(kind).unwrap();
            assert!(
                value.is_string(),
                "{kind:?} serialised as {value}, but the IPC contract says a string. \
                 An object here is rendered as a JSX child and throws at runtime"
            );
            assert_eq!(value.as_str(), Some(kind.as_str()));
        }
    }

    /// Round-trip, so `parse` and `as_str` stay inverse and the wire name is the same
    /// one `atype` stores. `shape` is deliberately absent: it is a read-only alias.
    #[test]
    fn every_kind_round_trips_through_its_wire_name() {
        for kind in all_kinds() {
            let json = serde_json::to_string(&kind).unwrap();
            let back: AnnotationKind = serde_json::from_str(&json).unwrap();
            assert_eq!(back, kind, "{json} did not round trip");
        }
    }

    /// An unknown name is refused rather than defaulted. `row_to_annotation` degrades a
    /// stray `atype` to `Rect` on purpose, but that is a decision made where the row is
    /// read; the deserialiser must not invent a kind it was not given.
    #[test]
    fn an_unknown_wire_name_is_refused() {
        let error = serde_json::from_str::<AnnotationKind>("\"scribble\"").unwrap_err();
        assert!(
            error.to_string().contains("scribble"),
            "the error should name the value it refused, said: {error}"
        );
        assert!(
            serde_json::from_str::<AnnotationKind>("{\"freetext\":\"textbox\"}").is_err(),
            "the old object form must not deserialise; accepting it would let a stale \
             front-end shape keep working while the contract says string"
        );
    }

    fn all_kinds() -> Vec<AnnotationKind> {
        vec![
            AnnotationKind::Highlight,
            AnnotationKind::Underline,
            AnnotationKind::Strikeout,
            AnnotationKind::Squiggly,
            AnnotationKind::Note,
            AnnotationKind::FreeText(FreeTextMode::Textbox),
            AnnotationKind::FreeText(FreeTextMode::Callout),
            AnnotationKind::FreeText(FreeTextMode::Typewriter),
            AnnotationKind::Ink,
            AnnotationKind::Line { arrow: false },
            AnnotationKind::Line { arrow: true },
            AnnotationKind::Rect,
            AnnotationKind::Oval,
            AnnotationKind::Image,
        ]
    }
}
