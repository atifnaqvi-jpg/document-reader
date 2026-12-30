//! Stage-1 constrained in-place text editing (P2.4 T2/T3/T4/T5).
//!
//! The pipeline is fixed by the design and each step has one owner:
//!
//! ```text
//! decode (T3e-bounded) → locate run → gate (T3) → mutate operands → re-encode
//!   → replace stream object → caller persists via editor::save (D2)
//! ```
//!
//! Three rules shape the code more than anything else:
//!
//! * **lopdf is the only writer** (T1/Q3). Nothing here calls PDFium. Width metrics come
//!   in as numbers the caller measured with PDFium, read-only; the mutation and the
//!   bytes written are pure lopdf.
//! * **A refusal names the gate** (T3/Q2). Every gate failure is
//!   [`AppError::TextRunNotEditable`] carrying a message that says which gate and, for
//!   the width gate, both measured widths. A refusal the user cannot act on is
//!   indistinguishable from a bug.
//! * **Stage 1 only** (T11). No font embedding, no subsetting, no reflow. When a run
//!   needs any of those, it is refused.

use lopdf::Document;

use crate::editor::geometry::{Point2, RunFrame};
use crate::editor::runmetrics::{CharSpan, PdfiumCharGrid};
use crate::editor::textlocate::{
    self, is_simple_font, page_id, ContentOperation, FontInfo, RawRun, RunId, XObjectRefusal,
};
use crate::model::AppError;

/// The Stage-1 admissibility gates (T3), each naming the reason it can refuse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// (a) a font the write path cannot read back — neither simple nor a readable Type0.
    FontEncoding,
    /// (b) `encode_text(decode_text(bytes)) == bytes` for the run.
    EncodingRoundTrip,
    /// (c) the font is not subset-flagged (`ABCDEF+`, partial glyphs).
    NotSubset,
    /// (d) the replacement fits the run's advance width at its font size.
    FitsWidth,
    /// (f) the content-stream run no longer matches the run the user picked (T4).
    RunMismatch,
    /// (g) the selected runs are not one contiguous, same-style span on one baseline
    /// (P2.6 T26).
    SelectionRange,
    /// (h) the run's glyphs are mirrored (`det M < 0`): the advance axis exists, but a
    /// replacement would read opposite to the direction the text is drawn (P2.7.4 Q5).
    MirroredText,
    /// (j) the drawing matrix has no area (`Tz == 0`), so the pen does not advance and no
    /// replacement can be laid out. Distinct from mirrored: nothing is drawn at all.
    DegenerateText,
    /// (i) the text sits in a Form XObject this walk refused to enter: nested past the cap, or
    /// drawing itself (P2.7.3 Q1). Carries no text, so there is nothing to rewrite.
    NestedXObject,
}

impl Gate {
    /// Stable identifier used in messages and the frontend, so a refusal can be
    /// asserted on and, later, translated without matching prose.
    pub fn name(self) -> &'static str {
        match self {
            Gate::FontEncoding => "font-encoding",
            Gate::EncodingRoundTrip => "encoding-round-trip",
            Gate::NotSubset => "not-subset",
            Gate::FitsWidth => "fits-width",
            Gate::RunMismatch => "run-mismatch",
            Gate::SelectionRange => "selection-range",
            Gate::MirroredText => "mirrored-text",
            Gate::DegenerateText => "degenerate-text",
            Gate::NestedXObject => "nested-xobject",
        }
    }

    /// A short, calm sentence naming the gate and the way out.
    pub fn message(self) -> &'static str {
        match self {
            Gate::FontEncoding => {
                "this text uses a CID/Type0 font that publishes no /ToUnicode, so it cannot \
                 be read back reliably; select a narrower range, or use the annotation tools \
                 to add a note"
            }
            Gate::EncodingRoundTrip => {
                "this run's font encoding cannot reproduce its own bytes, so an edit \
                 could corrupt it; select a narrower range, or use the annotation tools to \
                 add a note"
            }
            Gate::SelectionRange => {
                "these runs are not one unbroken line of the same typeface, so they cannot \
                 be replaced together; select a single run instead"
            }
            Gate::NotSubset => {
                "this run's font is an embedded subset with only the glyphs the \
                 original used; select a narrower range, or use the annotation tools to \
                 add a note"
            }
            Gate::FitsWidth => "the replacement is wider than the space available",
            Gate::RunMismatch => {
                "this text is not addressable in the page's content stream (or it changed \
                 since it was selected); select a narrower range, or use the annotation \
                 tools to add a note"
            }
            Gate::MirroredText => {
                "this text is mirrored, so a replacement would read against its drawing \
                 direction; select a narrower range, or use the annotation tools to add a note"
            }
            Gate::DegenerateText => {
                "this text is drawn with no horizontal scale, so it occupies no width to \
                 replace; select a narrower range, or use the annotation tools to add a note"
            }
            Gate::NestedXObject => {
                "this text sits in a form nested too deeply to edit, or in a form that draws \
                 itself; select a narrower range, or use the annotation tools to add a \
                 note"
            }
        }
    }
}

fn refuse(gate: Gate) -> AppError {
    AppError::TextRunNotEditable(format!("{} (gate: {})", gate.message(), gate.name()))
}

/// A run's Stage-1 admissibility, precomputed for the picker so the UI can grey out
/// runs the write path will refuse (P2.4 §4: "refusal reasons are pre-computed, not
/// discovered after typing").
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Admissibility {
    pub editable: bool,
    /// Name of the first violated gate, `None` when editable. The frontend shows
    /// `message` and keys off `gate`.
    pub gate: Option<String>,
    pub message: Option<String>,
}

impl Admissibility {
    fn editable() -> Self {
        Admissibility {
            editable: true,
            gate: None,
            message: None,
        }
    }

    fn refused(gate: Gate) -> Self {
        Admissibility {
            editable: false,
            gate: Some(gate.name().to_string()),
            message: Some(gate.message().to_string()),
        }
    }

    /// A refusal whose prose is the caller's rather than the gate's stock sentence.
    ///
    /// T21 needs this: an unpaired run is refused `run-mismatch`, but the *reason* the user
    /// must see is that no rendered box was found — an unpaired run and a changed run share a
    /// gate while needing different explanations.
    fn refused_with(gate: Gate, message: &str) -> Self {
        Admissibility {
            editable: false,
            gate: Some(gate.name().to_string()),
            message: Some(message.to_string()),
        }
    }
}

/// The font facts that gate (a), (b) and (c) depend on, resolved for one run.
///
/// Kept separate from [`Admissibility`] so the same checks run both when the picker
/// asks (to grey a run out) and immediately before a write (to re-validate), with no
/// chance of the two drifting.
#[derive(Debug, Clone)]
pub struct RunGates {
    pub font: FontInfo,
    /// True when `encode_text(decode_text(bytes)) == bytes` for the run's bytes.
    pub round_trips: bool,
    /// True when the run's frame reverses handedness, so its glyphs are reflected
    /// (P2.7.4 Q5).
    pub mirrored: bool,
    /// True when the drawing matrix has no area (`Tz == 0`, or a degenerate `tm x ctm`), so
    /// the run has no advance axis at all. Distinct from mirrored: nothing can be drawn.
    pub degenerate: bool,
    /// Why this run is a Form XObject refusal placeholder (P2.7.3 X1), if it is one.
    pub nested_xobject: Option<XObjectRefusal>,
    /// A CID/Type0 font's `/ToUnicode` exists, so its codes can be read back (P2.7.5).
    /// Meaningless for a simple font.
    pub cid_readable: bool,
}

/// Resolves the font gates for a run.
///
/// An unresolvable font is not an error here: it is simply not editable, and the
/// caller reports that as a gate refusal. Only a genuinely unreadable document (no
/// page, no content) surfaces as an error.
pub fn resolve_gates(document: &Document, page: u32, run: &RawRun) -> Result<RunGates, AppError> {
    let page_id = page_id(document, page)?;
    // A placeholder run has no font — there is no text — and the refusal it carries is the
    // answer, so `nested-xobject` outranks every font gate including `simple-font` (X1).
    if run.xobject_refusal.is_some() {
        return Ok(RunGates {
            font: FontInfo {
                key: run.font_key.clone(),
                base_font: None,
                subtype: None,
            },
            round_trips: false,
            mirrored: false,
            degenerate: run.frame.is_degenerate(),
            nested_xobject: run.xobject_refusal,
            cid_readable: false,
        });
    }
    // P2.7.3 §6: the run's font is resolved at the level the run is addressed in. A form
    // usually declares its own `/Font` and the page may not name that resource at all.
    let font = textlocate::font_info_at(document, page_id, &run.id.xobject_path, &run.font_key)
        .ok_or_else(|| {
            AppError::TextRunNotEditable(format!(
                "this run's font ({}) could not be resolved; select a narrower range, or use the \
                 annotation tools to add a note (gate: {})",
                String::from_utf8_lossy(&run.font_key),
                Gate::FontEncoding.name()
            ))
        })?;

    // Gate (b) for a simple font. `/ToUnicode` is tried first, because a font we embedded
    // (MECH-B) states its codes there and lopdf cannot resolve its `uniXXXX` `/Differences`
    // names -- `get_font_encoding` would silently fall back to StandardEncoding and the gate
    // would test a mapping the file does not use.
    let round_trips =
        textlocate::font_dictionary_at(document, page_id, &run.id.xobject_path, &run.font_key)
            .map(|font| {
                if let Some(text) =
                    crate::editor::substitute::decode_simple(document, &font, &run.bytes)
                {
                    return crate::editor::substitute::encode_simple(document, &font, &text)
                        .is_some_and(|bytes| bytes == run.bytes);
                }
                font.get_font_encoding(document)
                    .map(|encoding| {
                        let text = encoding.bytes_to_string(&run.bytes).unwrap_or_default();
                        encoding.string_to_bytes(&text) == run.bytes
                    })
                    .unwrap_or(false)
            })
            .unwrap_or(false);

    // P2.7.5: a Type0 run's bytes are codes, so its own round-trip is decided by the CID
    // codec rather than by lopdf's one-byte encoding machinery.
    let cid_readable =
        crate::editor::cid::resolve_at(document, page_id, &run.id.xobject_path, &run.font_key)
            .map(|cid| cid.is_readable())
            .unwrap_or(false);

    Ok(RunGates {
        font,
        round_trips,
        mirrored: run.frame.is_mirrored(),
        degenerate: run.frame.is_degenerate(),
        nested_xobject: run.xobject_refusal,
        cid_readable,
    })
}

/// The a/b/c verdict for a run, independent of the width gate (which needs PDFium and
/// is folded in by the caller).
///
/// Stage 2 (T14) keeps the SimpleFont and EncodingRoundTrip refusals exactly as Stage 1
/// had them, and **stops refusing a subset font**: a subset is now the *trigger* for
/// MECH-A substitution, whose keep-original/substitute decision needs the replacement text
/// (T11) and therefore cannot be made here. The picker therefore offers a subset run as
/// editable and the write path resolves the font; a replacement the original cannot set and
/// no substitute can cover still refuses, with `GLYPHS_NOT_COVERABLE` or
/// `SUBSTITUTE_REFUSED`.
pub fn font_admissibility(gates: &RunGates) -> Admissibility {
    // P2.7.4: rotation is no longer a refusal - a turned run is measured along its own
    // advance axis. Mirroring still is: the axis exists, but the glyphs run counter to it, so
    // a replacement would be drawn reflected and the caret has no honest meaning (Q5).
    if gates.degenerate {
        return Admissibility::refused(Gate::DegenerateText);
    }
    if gates.mirrored {
        return Admissibility::refused(Gate::MirroredText);
    }
    // A placeholder is not text: there is no operand to rewrite, so the only honest answer is
    // that the text inside that form is out of reach (P2.7.3 Q1/§4.2).
    if let Some(reason) = gates.nested_xobject {
        return Admissibility::refused_with(Gate::NestedXObject, reason.message());
    }
    // (a) P2.7.5: a simple font is written through its own one-byte encoding; a Type0 is
    // written as two-byte codes through its `/ToUnicode` and (under Identity) its program.
    // Anything else cannot be read back at all, which is the only thing this gate refuses.
    let simple = is_simple_font(&gates.font);
    if !simple && !gates.cid_readable {
        return Admissibility::refused(Gate::FontEncoding);
    }
    // A simple font's round-trip is a prerequisite here. A CID run has no one-byte
    // round-trip to check: its bytes are codes, and the codec answers coverage per
    // replacement character when the write path encodes it.
    if simple && !gates.round_trips {
        return Admissibility::refused(Gate::EncodingRoundTrip);
    }
    Admissibility::editable()
}

/// Measures a replacement string in PDF points, as the caller measured it with PDFium.
///
/// A trait object rather than a plain `f32` so the width gate cannot be satisfied by a
/// stale number: the caller must have measured *this* string (T3d), and the tests can
/// inject a deterministic metric without PDFium.
pub type WidthMeasure<'a> = &'a dyn Fn(&str) -> Result<f32, AppError>;

/// Checks gate (d): the replacement must fit the run's advance width.
///
/// The tolerance is `old_width + max(0.5pt, 1% of old_width)` (O1, confirmed): metric
/// rounding across font programs is real, and refusing on a tenth of a point would make
/// the feature feel broken. Anything beyond that is a hard refusal that reports **both**
/// measured widths, because "it does not fit" without the numbers is not actionable.
pub fn width_refusal(old_width: f32, new_width: f32) -> Option<AppError> {
    if fits_within(old_width, new_width) {
        return None;
    }
    Some(AppError::TextRunNotEditable(fits_width_message(
        old_width, new_width, None,
    )))
}

/// Whether a replacement at `new_width` fits the run's `old_width` under the width gate's
/// tolerance. `false` means the gate refuses.
pub fn fits_within(old_width: f32, new_width: f32) -> bool {
    let tolerance = tolerance_for(old_width);
    new_width <= old_width + tolerance
}

/// The width gate's tolerance: `max(0.5pt, 1% of old_width)` (O1, confirmed).
fn tolerance_for(old_width: f32) -> f32 {
    0.5_f32.max(old_width.abs() * 0.01)
}

/// The smallest horizontal scale (`Tz`) a "shrink the replacement" choice will use, as a
/// percentage (P3.13.1). Below this the glyphs are condensed past legibility, so the choice
/// refuses honestly rather than producing text the user cannot read.
pub const MIN_SHRINK_PERCENT: f32 = 50.0;

/// The smallest point size a "reduce the font size" choice will use (P3.13.1). Same reason
/// as [`MIN_SHRINK_PERCENT`]: below this, refuse instead of writing unreadable text.
pub const MIN_FONT_SIZE: f32 = 4.0;

/// P3.13.1: the choice a user made on a `fits-width` refusal, carried on the edit request.
///
/// The wire carries a plain string (`"shrink"` / `"font-size"`); the command layer parses it
/// into this so the editor never sees an unvalidated mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFit {
    /// Condense the replacement horizontally (`Tz`) so it fits the run's available width.
    Shrink,
    /// Reduce the run's point size (`Tf`) so the replacement fits.
    FontSize,
    /// P3.13.2: allow the replacement to span the end-of-line boundary, wrapping at a word
    /// break onto the following line.
    Extend,
}

/// The alternatives a `fits-width` refusal offers, computed from the same widths the gate
/// compared (P3.13.1).
///
/// `font_size` is the point size the replacement would be written at, on the same metrics the
/// gate used; `shrink_percent` is the horizontal scale (as a percentage, `Tz`) it would be
/// condensed to. An alternative whose required scale or size falls below its readable floor is
/// `None`: the message and the buttons omit it rather than offer a route that will be refused.
pub fn overflow_alternatives(
    old_width: f32,
    new_width: f32,
    font_size: f32,
    following_line: bool,
) -> crate::model::TextOverflowAlternatives {
    let factor = if new_width > 0.0 && old_width > 0.0 {
        old_width / new_width
    } else {
        0.0
    };
    let percent = factor * 100.0;
    let shrink_percent =
        (percent.is_finite() && (MIN_SHRINK_PERCENT..100.0).contains(&percent)).then_some(percent);
    let reduced = font_size * factor;
    let font_size =
        (reduced.is_finite() && reduced >= MIN_FONT_SIZE && factor < 1.0).then_some(reduced);
    crate::model::TextOverflowAlternatives {
        shrink_percent,
        font_size,
        following_line,
    }
}

/// The `fits-width` refusal's sentence, with the P3.13.1 alternatives named when any exist.
///
/// Kept in one place so the gate's own refusal and reflow's content-box refusal (R3, which
/// reaches the user through this gate) cannot drift apart. Both measured widths survive
/// verbatim: the user is judged by this gate, so the sentence must say what it compared.
pub fn fits_width_message(
    old_width: f32,
    new_width: f32,
    alternatives: Option<&crate::model::TextOverflowAlternatives>,
) -> String {
    let mut offers: Vec<String> = Vec::new();
    if let Some(alternatives) = alternatives {
        if let Some(percent) = alternatives.shrink_percent {
            offers.push(format!("shrink the replacement to {percent:.0}%"));
        }
        if let Some(size) = alternatives.font_size {
            offers.push(format!("reduce the font size to {size:.1}pt"));
        }
        if alternatives.following_line {
            offers.push("extend onto the following line".to_string());
        }
    }
    if offers.is_empty() {
        return format!(
            "the replacement needs {new_width:.1}pt, available {old_width:.1}pt; \
             select a narrower range, or use the annotation tools to add a note \
             (gate: {})",
            Gate::FitsWidth.name()
        );
    }
    format!(
        "the replacement needs {new_width:.1}pt, available {old_width:.1}pt; you can {}; \
         or select a narrower range, or use the annotation tools to add a note (gate: {})",
        offers.join(", "),
        Gate::FitsWidth.name()
    )
}

/// The P3.13.1 `fits-width` refusal: the gate's sentence plus the alternatives the UI offers.
pub struct FitsWidthRefusal {
    pub old_width: f32,
    pub new_width: f32,
    pub font_size: f32,
    pub following_line: bool,
}

impl FitsWidthRefusal {
    /// Builds the refusal `AppError`, computing the alternatives from the widths it names.
    pub fn into_error(self) -> AppError {
        let alternatives = overflow_alternatives(
            self.old_width,
            self.new_width,
            self.font_size,
            self.following_line,
        );
        AppError::TextRunFitsWidth {
            message: fits_width_message(self.old_width, self.new_width, Some(&alternatives)),
            alternatives,
        }
    }
}

/// Whether a line of text follows `run`: another run in the same content level on a lower
/// baseline by more than the baseline tolerance (P3.13.1; the multi-line growth itself is
/// P3.13.2).
fn following_line_exists(runs: &[RawRun], run: &RawRun) -> bool {
    let baseline = run.baseline();
    runs.iter().any(|candidate| {
        candidate.id.xobject_path == run.id.xobject_path
            && baseline - candidate.baseline() > BASELINE_TOLERANCE
    })
}

/// A chosen fit that cannot apply to the selected shape, in its own words (P3.13.4).
fn fit_shape_refusal(reason: &str) -> AppError {
    AppError::TextRunNotEditable(format!(
        "the chosen fit cannot apply: {reason}; select a narrower range, or use the annotation \
         tools to add a note (gate: {})",
        Gate::FitsWidth.name()
    ))
}

/// P3.13.1/P3.13.4: resolves a chosen fit into the concrete scaling the writer will apply.
///
/// Returns `Ok(None)` when the required scale/size is below the readable floor (the ordinary
/// fits-width refusal then speaks). Returns `Err` when the selected shape cannot be scaled or
/// resized by one showing operation — a range, or a merged run that shares the head showing
/// operation with unselected text — naming that reason rather than repeating the original
/// refusal verbatim.
fn fit_write_for(
    choice: TextFit,
    request: &EditRequest<'_>,
    run: &RawRun,
    scaled_new_width: f32,
    runs: &[RawRun],
) -> Result<Option<textlocate::FitWrite>, AppError> {
    if !request.range.is_empty() {
        return Err(fit_shape_refusal(
            "a selection of several runs cannot be scaled or resized as one run",
        ));
    }
    let head = &request.run_id;
    if request
        .fragments
        .iter()
        .any(|f| f.run_id.xobject_path != head.xobject_path)
    {
        return Err(fit_shape_refusal(
            "the merged fragments live at more than one content level",
        ));
    }
    // The merged write puts the whole replacement in the head showing operation and clears
    // every tail fragment, so a scale/size wrapped around that one operation applies to the
    // whole merged run. It must not also draw a run the user did not select.
    let selected: Vec<&RunId> = std::iter::once(head)
        .chain(request.fragments.iter().map(|f| &f.run_id))
        .collect();
    let shared_op_has_other_runs = runs.iter().any(|candidate| {
        candidate.id.op_index == head.op_index
            && candidate.id.xobject_path == head.xobject_path
            && !selected.contains(&&candidate.id)
    });
    if shared_op_has_other_runs {
        return Err(fit_shape_refusal(
            "the merged run shares its showing operation with text that was not selected, so \
             scaling it would change that text too",
        ));
    }
    if scaled_new_width <= 0.0 {
        return Ok(None);
    }
    let factor = request.old_width / scaled_new_width;
    if !(factor > 0.0 && factor < 1.0) {
        return Ok(None);
    }
    match choice {
        TextFit::Shrink => {
            let percent = factor * 100.0;
            Ok((percent >= MIN_SHRINK_PERCENT).then_some(textlocate::FitWrite::Shrink { percent }))
        }
        TextFit::FontSize => {
            let size = run.font_size * factor;
            Ok((size >= MIN_FONT_SIZE).then_some(textlocate::FitWrite::FontSize { size }))
        }
        // P3.13.2: extending is a multi-line write, not a text-state wrapper.
        TextFit::Extend => Ok(None),
    }
}

/// One run as the picker presents it (P2.4 §4): the address the write path will use, the
/// text the user sees, where it sits on the page, and whether Stage 1 will accept it.
///
/// PDFium supplies `rect`/`font_name`/`font_size`/`width` — display and measurement only.
/// The **address** (`run_id`) and the admissibility verdict come from lopdf, because those
/// are the things the write path depends on and PDFium's reconstruction must never be
/// mistaken for them (T4).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageTextRun {
    pub run_id: RunId,
    /// The decoded text, shown to the user and re-validated at write time. For a merged run
    /// this is the **joined** fragment text; the per-fragment text lives in `fragments`.
    pub text: String,
    /// The showing operator (`Tj`, `TJ`, `'`, `"`), for diagnostics. For a merged run, the
    /// head fragment's operator.
    pub operator: String,
    /// Resource name of the font (`F1`).
    pub font_key: String,
    /// Font facts for the refusal message.
    pub font_name: String,
    pub font_size: f32,
    /// Bounding box in PDF points, origin bottom-left; `None` when PDFium could not match
    /// this run, in which case the UI must not offer it.
    pub rect: Option<crate::editor::geometry::PdfRect>,
    /// Measured advance width in points (PDFium), the `old_width` the width gate uses.
    ///
    /// P2.4.2 T22: this is the run's **own** measured span, never an inherited box width. A
    /// paired box supplies it only when the pair is strong *and* the box is no wider than
    /// `span × BOX_SPAN_SLACK`; otherwise the span wins and the box is flagged
    /// [`Self::box_suspicious`]. `None` when nothing is measurable — the run is then refused by
    /// the width gate rather than trusted to a possibly line-sized box.
    pub width: Option<f32>,
    /// True when the run's paired box is far wider than its own span (P2.4.2 T22).
    ///
    /// The 0.4.1 `ence` orphan paired to a line-sized box. Such a pair is flagged, never
    /// merged, and never trusted for its box width. When the span is measurable the run stays
    /// editable (the span is a good quota); when it is not, the group refuses.
    #[serde(default)]
    pub box_suspicious: bool,
    /// The precomputed Stage-1 verdict. `editable` is false for a gate refusal *or* for a
    /// run with no PDFium geometry (nothing to click, nothing to measure).
    pub admissibility: Admissibility,
    /// How the run paired with a rendered box (P2.4.1 T17/T21). `None` means no plausible
    /// box: the run was refused `run-mismatch` naming that reason.
    pub pair_confidence: Option<PairConfidence>,
    /// How many content-stream fragments this run joins (P2.4.1 T18). `1` for an ordinary
    /// single-operand run, `> 1` for a merged run.
    pub fragment_count: usize,
    /// The individual fragments of a merged run, head first, each described exactly as a
    /// single run (P2.4.1 O-Pair-3: the picker expands to this second level). Empty for an
    /// ordinary run, whose own fields already describe its single operand.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fragments: Vec<PageTextRun>,
    /// False when the run sits under an `/ActualText` that could not be updated with the edit
    /// (P2.7.1 T30), so the UI can warn that the document's accessible text still reads the
    /// old string. Always true for an untagged run.
    pub actual_text_preserved: bool,
    /// The marked-content ids the run sits under, innermost stack entries included (P3.15).
    /// Empty on an untagged page; used by the Accessibility panel to highlight a tag node's
    /// content on the page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcids: Vec<i64>,
}

impl PageTextRun {
    /// True for a run the picker may offer as an edit target.
    pub fn editable(&self) -> bool {
        self.admissibility.editable
    }
}

/// How confidently a lopdf run was matched to a rendered box (P2.4.1 §3.3).
///
/// * **Strong** — the origin lies inside the box (within a font-size-relative tolerance) and
///   the box's baseline agrees within 0.5pt.
/// * **Weak** — nearest-only geometry: either the box does not contain the origin or its
///   baseline disagrees. The pair is still offered (geometry is the point), but flagged so
///   the write path knows it is a lower-confidence match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PairConfidence {
    Strong,
    Weak,
}

/// The tolerance for the "origin lies inside the box" test, in points.
///
/// **Relative to the font size**, never an absolute constant (P2.4.1 T19's rule, applied to
/// pairing too): one page carries 9pt body text and 24pt headings, and a fixed half-point
/// would be far too tight for one and too loose for the other. 0.25em also covers the left
/// side bearing that puts a box's ink to the *right* of the pen origin (measured ~0.08em).
fn origin_tolerance(font_size: f32) -> f32 {
    // `abs`: a negative `Tf` size is legal and PDFlib emits it, so the tolerance must scale
    // with the magnitude. Without this a `-12 Tf` run got the 0.5pt floor instead of 3pt.
    (0.25 * font_size.abs()).max(0.5)
}

/// The baseline agreement required to call a pair strong, in points (P2.4.1 T19/§3.3).
pub(crate) const BASELINE_TOLERANCE: f32 = 0.5;

/// The largest horizontal gap two fragments may have and still merge, as a fraction of the
/// font size (P2.4.1 T19).
///
/// Relative, never an absolute constant: the same PDF carries 9pt body text and 24pt
/// headings, and a fixed quarter-point would either split words in the headings or weld
/// separate words together in the body. A quarter of an em is comfortably tighter than the
/// space glyph (≈0.28em in Helvetica) and comfortably looser than the left side bearing plus a
/// kerning pair.
const MERGE_GAP_EM: f32 = 0.25;

/// The widened gap two fragments may have and still merge **when PDFium's own text shows a
/// real space at that boundary** (P2.4.2 O-Chain-2).
///
/// Word and PowerPoint exports often carry an inter-word space as a *kerning shift* rather
/// than a space glyph: the bytes read `foo` then `bar` with no `0x20` between them, while the
/// rendered line plainly reads `foo bar`. PDFium reconstructs that gap as a space; when it
/// does, the two fragments are one word-space apart and a half-em is the honest bound. When it
/// does not, the quarter-em bound above still applies, so a genuinely large kern is not welded
/// into one run.
const MERGE_GAP_SPACE_EM: f32 = 0.5;

/// The overlap past which two fragments are *not* the same chain, as a fraction of the font
/// size (P2.4.2 O-Chain-2's overlap guard).
///
/// Two fragments on one baseline should never overlap by more than a hair of side bearing.
/// A negative gap beyond this means the run's measured advance overshot its ink — a
/// mis-measure rather than a real adjacency — so the chain breaks there instead of joining two
/// runs whose written bytes would step on each other.
const MERGE_OVERLAP_EM: f32 = 0.05;

/// The size-equality tolerance, in points, for two fragments on one baseline (P2.4.2).
const SIZE_TOLERANCE_PT: f32 = 0.2;

/// The size-equality tolerance as a fraction of the size — the larger of the two rules applies
/// (P2.4.2: `|Δ| ≤ max(0.2pt, 1% of size)`).
const SIZE_TOLERANCE_FRACTION: f32 = 0.01;

/// The largest a paired box may be, relative to the run's own measured span, and still be
/// trusted as the width-gate old width (P2.4.2 T22).
///
/// A box far wider than the span it supposedly measures is a *line* box that a small run
/// claimed — the 0.4.1 `ence` orphan, whose ~14pt tail paired to a ~300pt line and passed a
/// ~110pt replacement. `1.25` leaves room for the ordinary ink/advance difference (a box is
/// ink, an advance is a pen move) while refusing anything line-sized.
const BOX_SPAN_SLACK: f32 = 1.25;

/// The refusal for a run whose width cannot be measured at all (P2.4.2 T22).
///
/// It is a **width-gate** refusal — the gate the user is about to be judged by — so it names
/// `fits-width`, but its reason is the measurement, not the overflow: no span could be located
/// and the box may be a whole line. Trusting it is exactly the 0.4.1 bug, so the safe direction
/// is to refuse and point at the annotation. It must not claim the *font* lacks metrics: that
/// was measurably false for a standard-14 face under a shear, and a wrong reason sends the user
/// to a remedy that cannot help.
const UNMEASURABLE_WIDTH_MESSAGE: &str = "the width of this run cannot be measured, so a \
     replacement cannot be checked against it; select a narrower range, or use the annotation \
     tools to add a note (gate: fits-width)";

/// Whether two `Tf` sizes are the same fragment's (P2.4.2, relative rule).
///
/// The flat 0.1pt rule of P2.4.1 broke chains over rendering-scale rounding on a large face:
/// a 48pt run measured `48.0` in one operand and `48.05` in the next is the same run, and a
/// tenth of a point would split it. One percent of the size (or a fifth of a point, whichever
/// is larger) tracks the eye instead of the fourth decimal.
fn sizes_match(a: f32, b: f32) -> bool {
    let tolerance = SIZE_TOLERANCE_PT.max(SIZE_TOLERANCE_FRACTION * a.abs().max(b.abs()));
    (a - b).abs() <= tolerance
}

/// The gap below which two fragments on one baseline are joined (P2.4.1 T19 / P2.4.2
/// O-Chain-2).
fn gap_tolerance(font_size: f32, space_at_boundary: bool) -> f32 {
    let em = if space_at_boundary {
        MERGE_GAP_SPACE_EM
    } else {
        MERGE_GAP_EM
    };
    em * font_size
}

/// One lopdf run's match to a rendered box.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pair {
    rect: usize,
    confidence: PairConfidence,
    /// The run's own text as found in PDFium's **character grid**, and the span its characters
    /// occupy (P2.4.3 T23a). `None` when the text could not be located on the paired baseline —
    /// the walk is then unavailable and the quota falls through to the font metrics (T23d).
    ///
    /// This is the measurement the P2.4.3 field report needed: it works for a font whose program
    /// carries no readable metrics, because it is read from the *rendered* page.
    span: Option<CharSpan>,
    /// True when this box is the **smallest** box containing the run's origin (P2.4.3 T23c's
    /// clause 3). Only such a box may stand in for an unmeasurable span: a larger box that also
    /// contains the origin is a line the run only occupies part of.
    smallest_containing: bool,
}

/// The tolerance with which a grid character's pen origin may precede the run's text-space
/// origin and still be taken as that run's first character (P2.4.3 T23a).
///
/// Deliberately far tighter than [`origin_tolerance`], which exists to absorb a *box's* ink
/// offset. Here the two numbers are the same quantity measured twice — the text-space origin
/// lopdf computes from `Tm` and the pen origin PDFium reports — so only float rounding
/// separates them. Loosening this to the pairing tolerance would let a narrow glyph re-anchor
/// its neighbour's character as its own (an `l` advances only 2.66pt at 12pt, while the pairing
/// tolerance is 3pt), which reads as a large *overlap* at the seam and breaks a chain that is
/// genuinely whole. When the two origins disagree by more than this, the walk simply finds
/// nothing and the span falls back to the font metrics — the safe direction.
const ANCHOR_TOLERANCE: f32 = 0.1;

/// A box's extent along a frame's advance axis.
fn rect_along(rect: &crate::editor::runmetrics::PdfiumRun, frame: RunFrame) -> (f32, f32) {
    let corners = [
        Point2::new(rect.x0, rect.y0),
        Point2::new(rect.x0, rect.y1),
        Point2::new(rect.x1, rect.y0),
        Point2::new(rect.x1, rect.y1),
    ];
    corners
        .iter()
        .map(|p| frame.along(*p))
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), value| {
            (lo.min(value), hi.max(value))
        })
}

/// A `PdfRect`'s extent along a frame's advance axis.
fn pdf_rect_along(rect: &crate::editor::geometry::PdfRect, frame: RunFrame) -> (f32, f32) {
    let corners = [
        Point2::new(rect.x0, rect.y0),
        Point2::new(rect.x0, rect.y1),
        Point2::new(rect.x1, rect.y0),
        Point2::new(rect.x1, rect.y1),
    ];
    corners
        .iter()
        .map(|p| frame.along(*p))
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), value| {
            (lo.min(value), hi.max(value))
        })
}

/// A box's extent across a frame's advance axis.
fn rect_across(rect: &crate::editor::runmetrics::PdfiumRun, frame: RunFrame) -> (f32, f32) {
    let corners = [
        Point2::new(rect.x0, rect.y0),
        Point2::new(rect.x0, rect.y1),
        Point2::new(rect.x1, rect.y0),
        Point2::new(rect.x1, rect.y1),
    ];
    corners
        .iter()
        .map(|p| frame.across(*p))
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), value| {
            (lo.min(value), hi.max(value))
        })
}

/// The baseline band a run's characters must sit in to count as that run's (P2.4.3 T23a).
///
/// Centred on the paired box's near edge across the advance axis and widened by the same
/// font-size-relative tolerance pairing uses, so the walk stays on one line: half a point
/// would be too tight for a large face and too loose for a small one, exactly as
/// [`origin_tolerance`] argues for pairing. In the page frame the near edge is `rect.y0`, so
/// an unrotated caller sees the band it always did.
fn grid_band(
    rect: &crate::editor::runmetrics::PdfiumRun,
    frame: RunFrame,
    font_size: f32,
) -> (f32, f32) {
    let tol = origin_tolerance(font_size);
    let (near, _) = rect_across(rect, frame);
    (near - tol, near + tol)
}

/// Projects a page-space point onto a frame's axes, for the pairing comparisons.
fn projected(point: Point2, frame: RunFrame) -> (f32, f32) {
    (frame.along(point), frame.across(point))
}

/// Finds a run's text in PDFium's character grid, anchored at the run's own text-space origin
/// on the paired box's baseline (P2.4.3 T23a).
///
/// The anchor is what keeps a repeated word from measuring the *other* occurrence: the walk
/// starts at the first grid character at or after the run's origin, and every matched character
/// must also lie inside the paired box's x-window and the baseline band. Both anchors are
/// needed — the box window alone cannot separate `l` from the `l` beside it in one word, and the
/// origin alone cannot tell a run's line from the one above it.
fn locate_span(
    run: &RawRun,
    rect: &crate::editor::runmetrics::PdfiumRun,
    grid: &PdfiumCharGrid,
) -> Option<CharSpan> {
    let frame = run.frame;
    let band = grid_band(rect, frame, run.font_size);
    let (window_left, _) = rect_along(rect, frame);
    let window_left = window_left - origin_tolerance(run.font_size);
    // P2.7.4: the anchor is compared against the grid's page-space character origins, so it
    // must be composed. Using the text-space origin here reintroduced the mismatch for any
    // translated `cm` even once `pair_run` was fixed.
    let (origin_along, _) = projected(run.page_point(), frame);
    let anchor = window_left.max(origin_along - ANCHOR_TOLERANCE);
    let from = grid
        .chars
        .iter()
        .position(|ch| {
            let origin = Point2::new(ch.origin_x, ch.origin_y);
            (band.0..=band.1).contains(&frame.across(origin))
                && PdfiumCharGrid::along_min(ch, frame) >= anchor
        })
        .unwrap_or(0);
    grid.locate_in_frame(&run.text, from, band, window_left, frame)
}

/// Reads one baseline per box, once, for a whole page (P2.4.4 T24).
///
/// [`pair_run`] is called once per lopdf run, and each call compares against every box. Deriving
/// the box's rendered baseline from the character grid is a scan of the grid, so it is done once
/// here and handed in rather than recomputed per run.
fn box_baselines(
    rects: &[crate::editor::runmetrics::PdfiumRun],
    grid: &PdfiumCharGrid,
) -> Vec<f32> {
    // A box's baseline must be read in the frame it will be compared in. Until a run is
    // matched there is no frame to use, so the page frame is the fallback: it is the only
    // frame in which a horizontal box is ever compared, and `pair_run` re-reads a box's
    // baseline in the run's own frame before use.
    rects
        .iter()
        .map(|rect| rendered_baseline(rect, grid, RunFrame::PAGE))
        .collect()
}

/// Reads the rendered baseline of one box in a run's frame, on demand (P2.7.4).
///
/// [`box_baselines`] precomputes every baseline in the page frame, which is all a horizontal
/// comparison needs. A turned run's `across` coordinate is its page `x`, so the cached value
/// would be the wrong number; this recomputes for the boxes that run actually considers.
fn baseline_in_frame(
    rect: &crate::editor::runmetrics::PdfiumRun,
    baselines: &[f32],
    index: usize,
    grid: &PdfiumCharGrid,
    frame: RunFrame,
) -> f32 {
    if frame.is_horizontal() {
        baselines.get(index).copied().unwrap_or(rect.y0)
    } else {
        rendered_baseline(rect, grid, frame)
    }
}

/// Matches one lopdf run to a PDFium box by **geometry** (P2.4.1 T17), and walks its text in
/// the character grid for its own measured span (P2.4.3 T23a).
///
/// Text equality is demoted to a tiebreaker (P2.4.1 T17): the two libraries segment text
/// differently — PDFium joins a per-glyph `TJ` array into one run, lopdf splits it into one
/// run per operand — so matching on the reconstructed string fails for exactly the documents
/// this hotfix exists for. Position on the page does not care how either side split the line.
///
/// `baselines` carries each box's **rendered** baseline (P2.4.4 T24), read from the grid rather
/// than assumed to be the box's bottom edge, so a line with a descender still pairs strong.
fn pair_run(
    run: &RawRun,
    rects: &[crate::editor::runmetrics::PdfiumRun],
    baselines: &[f32],
    grid: &PdfiumCharGrid,
) -> Option<Pair> {
    let tol = origin_tolerance(run.font_size);
    // Every vertical comparison uses the **ink** baseline, not the pen: `Ts` moves the drawn
    // glyphs without moving the pen, so a superscript's pen sits below its own box (B-5).
    //
    // P2.7.4: and every *positional* comparison here uses **page** space, because the boxes
    // came from PDFium. Comparing a text-space origin to a page-space box silently failed to
    // pair any run under a non-identity `cm` -- which refused scale, translation and flip, not
    // just rotation.
    // P2.7.4: the comparisons are made in the run's own frame. `along` is the axis the text
    // advances on and `across` the line it sits on; in the page frame these are `x` and `y`,
    // so horizontal text compares exactly as before.
    let frame = run.frame;
    let (origin_along, _) = projected(run.page_point(), frame);
    let ink_across = run.page_baseline();

    let mut best: Option<Pair> = None;
    let mut best_key: Option<(bool, f32, f32, f32, bool)> = None;
    for (index, rect) in rects.iter().enumerate() {
        // `contains` uses the box grown by the tolerance, which absorbs the ink offset and a
        // small metric disagreement without reaching a neighbouring line.
        let (along_lo, along_hi) = rect_along(rect, frame);
        let (across_lo, across_hi) = rect_across(rect, frame);
        let contains = origin_along >= along_lo - tol
            && origin_along <= along_hi + tol
            && ink_across >= across_lo - tol
            && ink_across <= across_hi + tol;
        if !contains {
            continue;
        }
        let baseline = baseline_in_frame(rect, baselines, index, grid, frame);
        // `baselines` is the *rendered* baseline from the grid, so it already includes `Ts`.
        // Comparing the pen position instead would make every raised run a weak pair (B-5).
        let baseline_delta = (ink_across - baseline).abs();
        let strong = baseline_delta <= BASELINE_TOLERANCE;
        // Prefer strong over weak, then the smallest baseline delta, then the box the origin
        // sits deepest inside — and, per §3 step 2, exact text equality as the *final*
        // tiebreaker when two boxes agree on all of it. Text is only ever a tiebreaker here: it
        // never decides a pair the geometry already separated, which is the whole point of T17.
        //
        // Depth is measured as how far the origin falls outside the box (0 when inside), not as
        // the leftmost edge. The tolerance above deliberately reaches past a box's border, so at
        // a seam two boxes can both contain the origin, and leftmost then hands the run to the
        // *previous* box: `O` of `Overview` opens 0.48pt left of the ink of its own box and
        // 3.19pt past the bold box the line's earlier operation drew, which split the whole
        // tail of the line into singletons. Only when both boxes contain the origin equally
        // (a word box inside a line box) does the leftmost edge still decide, as before.
        let overshoot = (along_lo - origin_along)
            .max(origin_along - along_hi)
            .max(across_lo - ink_across)
            .max(ink_across - across_hi)
            .max(0.0);
        let key = (
            !strong,
            baseline_delta,
            overshoot,
            along_lo,
            run.text != rect.text,
        );
        if best_key.is_none_or(|current| key < current) {
            best_key = Some(key);
            best = Some(Pair {
                rect: index,
                confidence: if strong {
                    PairConfidence::Strong
                } else {
                    PairConfidence::Weak
                },
                span: locate_span(run, rect, grid),
                smallest_containing: smallest_containing(run, index, rects, tol),
            });
        }
    }
    if best.is_some() {
        return best;
    }

    // Nothing contains the origin. Fall back to the nearest box, but only when it is
    // *plausibly* the one this run belongs to — a run with no box anywhere near it is the
    // unpaired case T21 names, and guessing would put the run's text on the wrong line.
    let mut nearest: Option<(f32, usize, f32)> = None;
    for (index, rect) in rects.iter().enumerate() {
        let (along_lo, along_hi) = rect_along(rect, frame);
        let (across_lo, across_hi) = rect_across(rect, frame);
        let d_along = (along_lo - origin_along)
            .max(origin_along - along_hi)
            .max(0.0);
        let d_across = (across_lo - ink_across)
            .max(ink_across - across_hi)
            .max(0.0);
        let distance = d_along + d_across;
        if nearest.is_none_or(|(best, _, _)| distance < best) {
            nearest = Some((distance, index, along_lo));
        }
    }
    nearest
        .filter(|(distance, _, _)| *distance <= 2.0 * tol)
        .map(|(_, rect, _)| Pair {
            rect,
            confidence: PairConfidence::Weak,
            span: rects
                .get(rect)
                .and_then(|box_| locate_span(run, box_, grid)),
            smallest_containing: smallest_containing(run, rect, rects, tol),
        })
}

/// Locates one PDFium text object's **character window** in the grid (P2.4.4 T24).
///
/// The window is the contiguous range of grid indices whose non-generated characters spell the
/// object's own text, searched inside the object's box — the same baseline band and x-window
/// pairing uses ([`PdfiumCharGrid::locate`]). It is the coordinate system T24 assigns fragments
/// in: a fragment's true span is the union of the window's characters its decoded text occupies,
/// never the drifting text-space pen.
///
/// `locate` normalises whitespace on both sides, so a trailing space the object actually drew is
/// trimmed from its match. The window therefore extends forward over any further non-generated
/// character still inside the box (the pen has not left it) — that is where the trailing space
/// lives, and a fragment that ends in a space must be able to claim it.
fn object_window(
    rect: &crate::editor::runmetrics::PdfiumRun,
    grid: &PdfiumCharGrid,
    frame: RunFrame,
) -> Option<(usize, usize)> {
    let tol = origin_tolerance(rect.font_size);
    let (along_lo, along_hi) = rect_along(rect, frame);
    let (across_lo, across_hi) = rect_across(rect, frame);
    let band = (across_lo - tol, across_hi + tol);
    let span = grid.locate_in_frame(&rect.text, 0, band, along_lo - tol, frame)?;
    let mut last = span.last;
    while let Some(next) = grid.chars.get(last + 1) {
        if next.generated || next.unicode.is_none() {
            break;
        }
        let origin = Point2::new(next.origin_x, next.origin_y);
        // The *near* edge is what the original `next.x0` tested: a character belongs to the
        // box while it starts before the box's far edge. Comparing the far edge instead drops
        // the last glyph of every line (measured: 333pt against a true 342pt span).
        if !(band.0..=band.1).contains(&frame.across(origin))
            || PdfiumCharGrid::along_min(next, frame) > along_hi + tol
        {
            break;
        }
        last += 1;
    }
    Some((span.first, last))
}

/// Assigns every fragment the union of its object's characters, by character alignment (T24).
///
/// Each lopdf fragment is one operand of a `TJ`/`Tj` the producer emitted, so its decoded text is
/// a slice of the object's text: within one object the fragments are consecutive and their texts
/// concatenate to PDFium's reconstruction. The walk therefore takes the object's window and hands
/// each fragment, in order, exactly as many characters as its decoded text has — the same ToUnicode
/// CMap decoded both sides, so the lengths agree — and measures the fragment's span as the union of
/// those characters' advance boxes.
///
/// This is the T24 fix: the previous span anchored the walk on the run's **text-space origin**,
/// which a metrics-less font drifts left cumulatively, so a long fragment matched the wrong grid
/// characters. Aligning on the object's own characters removes the drifting quantity entirely.
///
/// PDFium-generated characters (a synthesised space at a kern seam, a `\r\n`) occupy grid slots but
/// no operand's bytes, so they are skipped and never assigned. A fragment whose characters do not
/// match the grid's in order — the two CMaps disagree for that operand — keeps the T23a
/// `locate_span` result: the safe direction, and no behaviour change for the mismatched fragment.
/// The cursor advances past the characters the attempt consumed either way, so a single mismatch
/// cannot knock every later fragment out of alignment.
fn assign_object_spans(
    runs: &[RawRun],
    pairs: &mut [Option<Pair>],
    rects: &[crate::editor::runmetrics::PdfiumRun],
    grid: &PdfiumCharGrid,
) {
    for (rect_index, rect) in rects.iter().enumerate() {
        let members: Vec<usize> = (0..runs.len())
            .filter(|index| pairs[*index].is_some_and(|pair| pair.rect == rect_index))
            .collect();
        if members.is_empty() {
            continue;
        }
        // The frame comes from the run that owns the box. Every member of one PDFium object
        // shares its text direction, so any member is a valid source; the head is used.
        let frame = runs[members[0]].frame;
        let Some((first, last)) = object_window(rect, grid, frame) else {
            continue;
        };

        // The window's assignable slots: characters that occupy bytes (generated ones do not).
        let slots: Vec<usize> = (first..=last)
            .filter(|index| {
                let ch = &grid.chars[*index];
                ch.unicode.is_some() && !ch.generated
            })
            .collect();

        let mut cursor = 0_usize;
        for &run_index in &members {
            let expected: Vec<char> = runs[run_index].text.chars().collect();
            if expected.is_empty() || cursor + expected.len() > slots.len() {
                continue;
            }
            let assigned = &slots[cursor..cursor + expected.len()];

            let identified = assigned
                .iter()
                .zip(expected.iter())
                .all(|(index, ch)| grid.chars[*index].unicode == Some(*ch));
            if !identified {
                // The fragment's text is not at this cursor: it was drawn before this box
                // opened (an operand straddling from the preceding box), so it consumes none
                // of *this* box's characters. Advancing anyway would shift every later member
                // by its length and leave them unmeasured — the Maastricht `Fundamental `
                // bug, where one straddling `ce. ` hid the whole next operand.
                continue;
            }
            cursor += expected.len();
            if let Some(pair) = pairs[run_index].as_mut() {
                pair.span = Some(PdfiumCharGrid::span_of(assigned, &grid.chars, frame));
            }
        }
    }
}

/// Re-derives spans for operations whose per-box alignment came out out-of-order (P2.5 T25b).
///
/// T24 aligns a box's members against that box's character window, which is exact only while
/// every operand of the box's operation stayed inside it. On a metrics-less face the producer
/// emits one `TJ` whose operands run past their box into the next one on the line, so a
/// line-sized box's window can also hold characters the operation never drew; an operand then
/// takes a span from the wrong part of the line. `Fundamental ` went unmeasured that way, and
/// the `concepts of pro` pick ended at the wrong glyph.
///
/// The operation is the reliable unit: its operands are consecutive in the content stream
/// *and* on the page, so their concatenated text locates in the grid as one contiguous run.
/// Only operations that are straddled are rewritten — their per-box spans are either missing
/// or not strictly increasing — so every ordinary line keeps T24's exact per-box result.
fn resync_straddled_op_spans(
    runs: &[RawRun],
    pairs: &mut [Option<Pair>],
    rects: &[crate::editor::runmetrics::PdfiumRun],
    grid: &PdfiumCharGrid,
) {
    let mut index = 0_usize;
    while index < runs.len() {
        let op_index = runs[index].id.op_index;
        let mut end = index;
        while end < runs.len() && runs[end].id.op_index == op_index {
            end += 1;
        }
        // The test below is the whole gate. Having metrics does not make T24's per-box
        // assignment exact: a `TJ` operand that runs past its box can still be matched to a
        // later box's characters — the Maastricht `o` of `operating` took the span of an `o`
        // 94pt to its left even though its font published `/Widths`.
        if end - index < 2 {
            index = end;
            continue;
        }
        let ordered = runs[index..end]
            .iter()
            .zip(&pairs[index..end])
            .all(|(_, pair)| match pair {
                None => true,
                Some(pair) => match pair.span {
                    None => false,
                    Some(span) => span.x1 >= span.x0,
                },
            });
        let monotonic = pairs[index..end]
            .iter()
            .filter_map(|pair| pair.and_then(|pair| pair.span))
            .zip(
                pairs[index..end]
                    .iter()
                    .filter_map(|pair| pair.and_then(|pair| pair.span))
                    .skip(1),
            )
            .all(|(head, next)| next.x0 >= head.x0);
        if ordered && monotonic {
            index = end;
            continue;
        }

        let text: String = runs[index..end]
            .iter()
            .map(|run| run.text.as_str())
            .collect();
        let Some(anchor) = (index..end).find(|run_index| pairs[*run_index].is_some()) else {
            index = end;
            continue;
        };
        let Some((rect, font_size)) = pairs[anchor]
            .and_then(|pair| rects.get(pair.rect))
            .map(|rect| (rect, runs[anchor].font_size))
        else {
            index = end;
            continue;
        };
        if text.trim().is_empty() {
            index = end;
            continue;
        }
        let frame = runs[anchor].frame;
        let band = grid_band(rect, frame, font_size);
        // The window opens where the operation starts drawing, not where its box starts: a
        // line-sized box reaches back to the line's margin, and locating from there would find
        // an earlier occurrence of the same text. A leading whitespace operand has no ink to
        // place it, so the first inked operand anchors.
        let (rect_along_lo, _) = rect_along(rect, frame);
        let Some(op_left) = (index..end)
            .find(|run_index| {
                !runs[*run_index].text.trim().is_empty()
                    && frame.along(runs[*run_index].page_point())
                        >= rect_along_lo - origin_tolerance(font_size)
            })
            .map(|run_index| frame.along(runs[run_index].page_point()))
        else {
            index = end;
            continue;
        };
        let window_left = op_left - origin_tolerance(font_size);
        let from = grid
            .chars
            .iter()
            .position(|ch| {
                let origin = Point2::new(ch.origin_x, ch.origin_y);
                (band.0..=band.1).contains(&frame.across(origin))
                    && PdfiumCharGrid::along_min(ch, frame) >= window_left
            })
            .unwrap_or(0);
        let Some(span) = grid.locate_in_frame(&text, from, band, window_left, frame) else {
            index = end;
            continue;
        };

        // Generated characters (a synthesised seam space, a line break) occupy grid slots but
        // no operand's bytes, so they are skipped — the same rule T24 applies.
        let mut slots: Vec<usize> = (span.first..=span.last)
            .filter(|slot| {
                let ch = &grid.chars[*slot];
                ch.unicode.is_some() && !ch.generated
            })
            .collect();
        // `locate` trims the needle's trailing whitespace, so an operation ending in a space
        // operand locates only through its last visible glyph. That operand still needs its
        // slot or the group's width falls back to the line-sized box.
        let trailing = text
            .chars()
            .rev()
            .take_while(|ch| ch.is_whitespace())
            .count();
        let total: usize = runs[index..end]
            .iter()
            .map(|run| run.text.chars().count())
            .sum();
        let tail_tol = origin_tolerance(font_size * 2.0);
        let (tail_near, _) = rect_across(rect, frame);
        let tail_band = (tail_near - tail_tol, tail_near + tail_tol);
        let mut next = span.last + 1;
        let mut added = 0;
        while added < trailing.min(total.saturating_sub(slots.len())) && next < grid.chars.len() {
            let ch = &grid.chars[next];
            let across = frame.across(Point2::new(ch.origin_x, ch.origin_y));
            if !(tail_band.0..=tail_band.1).contains(&across) {
                break;
            }
            if ch.unicode.is_some() && !ch.generated {
                slots.push(next);
                added += 1;
            }
            next += 1;
        }

        let mut cursor = 0_usize;
        for run_index in index..end {
            let expected: Vec<char> = runs[run_index].text.chars().collect();
            if expected.is_empty() || cursor + expected.len() > slots.len() {
                continue;
            }
            let assigned = &slots[cursor..cursor + expected.len()];
            let identified = assigned
                .iter()
                .zip(expected.iter())
                .all(|(slot, ch)| grid.chars[*slot].unicode == Some(*ch));
            if !identified {
                continue;
            }
            cursor += expected.len();
            if let Some(pair) = pairs[run_index].as_mut() {
                pair.span = Some(PdfiumCharGrid::span_of(assigned, &grid.chars, frame));
            }
        }

        index = end;
    }
}

/// The baseline PDFium rendered a box's text on, read from the character grid (P2.4.4 T24).
///
/// A box's `y0` is its **bottom edge**, and for any line containing a descender (`y`, `g`, `p`)
/// that edge sits *below* the baseline by the descender depth — `3.39pt` on the Maastricht line
/// at 15pt, because `versity` has a `y`. The baseline a pair must agree with is not that edge:
/// it is the pen origin PDFium reports for the line's characters, and every character on one
/// baseline shares it exactly (P2.4.3 T23a's grid). Reading it from the grid is the same
/// rendered-oracle rule T23/T24 use for spans.
///
/// Before this, `rect.y0` stood in for the baseline, which is exact only for a descender-free
/// line. On a line with a descender every fragment paired *weak* — the baseline "disagreement"
/// was the descender — and [`group_runs`] merges strong pairs only, so the line could not merge
/// however exact its spans were. When the grid carries nothing in the box's window the bottom
/// edge still stands in, so an in-memory test with an empty grid behaves exactly as before.
fn rendered_baseline(
    rect: &crate::editor::runmetrics::PdfiumRun,
    grid: &PdfiumCharGrid,
    frame: RunFrame,
) -> f32 {
    let tol = origin_tolerance(rect.font_size);
    let (along_lo, along_hi) = rect_along(rect, frame);
    let (across_lo, across_hi) = rect_across(rect, frame);
    // The modal pen origin of the box's own characters. Characters from the line above or below
    // sit in a different band and are excluded, so one line yields one baseline.
    let mut counts: Vec<(f32, usize)> = Vec::new();
    for ch in &grid.chars {
        if ch.generated || ch.unicode.is_none() {
            continue;
        }
        let point = Point2::new(ch.origin_x, ch.origin_y);
        let along = frame.along(point);
        let across = frame.across(point);
        if along < along_lo - tol || along > along_hi + tol {
            continue;
        }
        if !(across_lo - tol..=across_hi + tol).contains(&across) {
            continue;
        }
        match counts
            .iter_mut()
            .find(|(value, _)| (*value - across).abs() < 0.01)
        {
            Some((_, count)) => *count += 1,
            None => counts.push((across, 1)),
        }
    }
    counts
        .into_iter()
        .reduce(|best, current| {
            if current.1 > best.1 || (current.1 == best.1 && current.0 < best.0) {
                current
            } else {
                best
            }
        })
        .map(|(value, _)| value)
        .unwrap_or(across_lo)
}

/// True when `index` is the **smallest** box that contains the run's text-space origin.
///
/// T23c's clause 3 trusts a box only when it is the smallest one containing the run: on a line
/// of several boxes, the one a run's origin falls in and that no other containing box undercuts
/// is the run's own, while a box that several others nest inside is a line. Ties (two boxes the
/// same size) resolve to the first, which is the leftmost by input order.
fn smallest_containing(
    run: &RawRun,
    index: usize,
    rects: &[crate::editor::runmetrics::PdfiumRun],
    tol: f32,
) -> bool {
    let Some(candidate) = rects.get(index) else {
        return false;
    };
    // P2.7.4: page space, in the run's frame. The text-space `origin` is the same point only
    // under an identity CTM.
    let frame = run.frame;
    let along = frame.along(run.page_point());
    let across = run.page_baseline();
    let (candidate_lo, candidate_hi) = rect_along(candidate, frame);
    let width = candidate_hi - candidate_lo;
    !rects.iter().enumerate().any(|(other_index, other)| {
        if other_index == index {
            return false;
        }
        let (along_lo, along_hi) = rect_along(other, frame);
        let (across_lo, across_hi) = rect_across(other, frame);
        along >= along_lo - tol
            && along <= along_hi + tol
            && across >= across_lo - tol
            && across <= across_hi + tol
            && (along_hi - along_lo) < width
    })
}

/// True when the reconstructed text of two fragments shows a real space at their seam.
///
/// PDFium joins the operands of a kerned word into its box (T17), so when the two fragments
/// came from **different** PDFium boxes the seam is genuinely a break, not a kern; only a
/// shared box can hide a space. When they share a box, that box's own text is searched for a
/// space — the one signal that turns the widened `0.5em` gap on (P2.4.2 O-Chain-2). The space is
/// looked for as PDFium reports text, not as the operands read, because a producer that emitted
/// a space as kerning has no `0x20` byte to find.
fn space_at_boundary(
    head_index: usize,
    next_index: usize,
    pairs: &[Option<Pair>],
    rects: &[crate::editor::runmetrics::PdfiumRun],
) -> bool {
    let (Some(head_pair), Some(next_pair)) = (pairs[head_index], pairs[next_index]) else {
        return false;
    };
    if head_pair.rect != next_pair.rect {
        return false;
    }
    rects
        .get(head_pair.rect)
        .is_some_and(|rect| rect.text.contains(' '))
}

/// Whether a kerning seam between two fragments is a **word space** (P2.6 T26 item 4).
///
/// `space_at_boundary` can only see a space inside a *shared* box, which is exactly the case a
/// kern seam is not: PDFium reconstructs the space as a **generated** character precisely
/// because no single run drew one. This reads the character grid instead — the equivalent of
/// Acrobat's `ExplicitSpaceChars` reading-order repair.
///
/// A seam is a word space when the grid holds a generated space in the one slot between the
/// head's last character and the next fragment's first, and that generated character carries no
/// advance of its own. PDFium reports a kern-reconstructed space that way when it renders the
/// page as `foo bar`; `-400` and `-600` kerns are indistinguishable in the content stream, so
/// the renderer's reconstruction is the only evidence there is.
///
/// Several things this deliberately does **not** treat as a word space:
/// * a generated `\r\n` — a line break, not a space between words;
/// * a generated space with a non-zero advance — PDFium keeps a kern seam at zero advance, so
///   a positive advance would be a space it laid out itself, and inserting one would double it;
/// * a *narrow* seam. A compressed face whose glyphs advance unevenly also makes PDFium emit
///   generated spaces between letters of one word (`m o n th`); the word-space signal is the
///   gap size, so the seam must be at least a quarter em, the same bound O-Chain-2 uses for a
///   kerned word break;
/// * a seam either operand already brackets with whitespace, which would otherwise double it.
fn seam_is_word_space(
    head_index: usize,
    next_index: usize,
    runs: &[RawRun],
    pairs: &[Option<Pair>],
    grid: &crate::editor::runmetrics::PdfiumCharGrid,
) -> bool {
    let (Some(head_span), Some(next_span)) = (
        pairs[head_index].and_then(|pair| pair.span),
        pairs[next_index].and_then(|pair| pair.span),
    ) else {
        return false;
    };
    if next_span.first <= head_span.last {
        return false;
    }
    // Only the slots strictly between the two spans can hold the seam. Requiring exactly one
    // keeps a run of generated characters from being collapsed into a single space.
    let between = &grid.chars[head_span.last + 1..next_span.first];
    // P2.7.4: "no advance of its own" is measured along the run's axis. For a turned run the
    // page-space `x` extent of the generated slot is the glyph height, not an advance.
    let frame = runs[head_index].frame;
    let generated_advance = if between.len() == 1 {
        PdfiumCharGrid::along_max(&between[0], frame)
            - PdfiumCharGrid::along_min(&between[0], frame)
    } else {
        f32::INFINITY
    };
    if !(between.len() == 1
        && between[0].generated
        && between[0].unicode == Some(' ')
        && generated_advance.abs() < 0.01)
    {
        return false;
    }
    if runs[head_index].text.ends_with(char::is_whitespace)
        || runs[next_index].text.starts_with(char::is_whitespace)
    {
        return false;
    }
    // The seam's advance is the gap between the two measured spans.
    let seam = next_span.x0 - head_span.x1;
    let em = runs[head_index].font_size.max(f32::EPSILON);
    seam >= 0.25 * em
}

/// The gap between two consecutive fragments in points, measured the most exact way available
/// (P2.4.3 T23b).
///
/// * **Char-grid** — when both fragments were located in PDFium's character grid on this page,
///   the gap is `next.x0 − head.x1`, read off the rendered page. This is exact for *every* font
///   class, including the PowerPoint subsets whose program carries no metrics, and it replaces
///   the approximation wherever it is available.
/// * **In-file metrics** — otherwise the head's own exact advance (`advance_exact`, P2.4.2
///   Phase A) when the font has one.
/// * **Approximation** — last resort, exactly as P2.4.2 left it.
fn measured_gap(
    head: &RawRun,
    next: &RawRun,
    head_span: Option<CharSpan>,
    next_span: Option<CharSpan>,
) -> f32 {
    match (head_span, next_span) {
        (Some(head_span), Some(next_span)) => next_span.x0 - head_span.x1,
        _ => {
            // Both sides are lopdf quantities in **text space**, so this path needs no
            // projection: they share the head's frame and the difference cancels it.
            let advance = head.advance_exact.unwrap_or(head.advance);
            next.origin.0 - (head.origin.0 + advance)
        }
    }
}

/// Whether two consecutive fragments may be merged into one run (P2.4.1 T19 / P2.4.2 / P2.4.3).
///
/// All conditions are required: same font, a size that agrees within the *relative* tolerance
/// ([`sizes_match`]), the same baseline (0.5pt), and a horizontal gap that is
///
/// * at most `0.5em` when PDFium's reconstructed text carries a real space at the seam, else
///   at most `0.25em` ([`gap_tolerance`]); and
/// * no more overlapping than `-0.05em` ([`MERGE_OVERLAP_EM`]) — a larger overlap is a
///   mis-measure, and joining across it would let two fragments' bytes collide.
///
/// The gap itself comes from [`measured_gap`]: char-grid first (P2.4.3 T23b), then the exact
/// in-file advance, then the approximation. This is the chain-break fix in both senses: the
/// 0.4.1 approximation inflated the head's advance and pushed the seam negative, and the
/// approximation was the *only* source for a font with no metrics — which is why the Maastricht
/// line could not remerge even after P2.4.2.
fn mergeable(
    head: &RawRun,
    next: &RawRun,
    space: bool,
    head_span: Option<CharSpan>,
    next_span: Option<CharSpan>,
) -> bool {
    head.style_class == next.style_class
        // P2.7.5 §1.1(a): the same face, not merely the same style. `style_match` is coarse on
        // purpose (a producer's `F4`→`F5` weight swap must not split a line), so it also calls
        // `ArialMT`, `ABCDEE+Monaco` and `ABCDEE+Wingdings-Regular` all `Helvetica`. A merged
        // write draws everything through the head's font, so merging across faces would render
        // one face's text in another's glyphs and delete the rest.
        && head.face == next.face
        // P2.7.5: a merged write puts the whole replacement in the head fragment and clears the
        // rest, drawing all of it through the head's font. So a fragment whose font cannot draw
        // arbitrary text is not a write target, whatever other fragments share its style — the
        // Maastricht line's `F3` Monaco and `F6` Monaco/Identity-H are one style class and two
        // different codecs, and the Wingdings `F7` icon is a third.
        && head.composable
        && next.composable
        // P2.7.3 X1: a placeholder is not text, and two of them are not one run. Nor may a
        // run inside a form merge with one on the page: they have different addresses, so a
        // single write could not clear both.
        && head.xobject_refusal.is_none()
        && next.xobject_refusal.is_none()
        && head.id.xobject_path == next.id.xobject_path
        // P2.7.1 T27/T28: a tagged unit is a boundary the document itself drew. Two fragments
        // in different `MCID`s are not one editable run, however perfectly their geometry
        // abuts -- a table cell beside its neighbour, a caption under its figure. Untagged
        // pages compare `None == None` and are unchanged.
        && head.merge_scope() == next.merge_scope()
        && sizes_match(head.font_size, next.font_size)
        // P2.7.1 B-5: `Ts` moves the ink without moving the pen, so the baseline a merge
        // compares is `origin.1 + rise`. Two runs with different rises are on different lines
        // even when their pens agree.
        // P2.7.4 Q7: two fragments at different angles are not one line. A merged write puts
        // the whole replacement in the head fragment, drawn through the head's matrix, so the
        // tail's text would move if its direction disagreed.
        && head.frame.same_direction(&next.frame)
        && (head.baseline() - next.baseline()).abs() <= BASELINE_TOLERANCE
        && {
            let gap = measured_gap(head, next, head_span, next_span);
            gap <= gap_tolerance(head.font_size, space) && gap >= -MERGE_OVERLAP_EM * head.font_size
                // P2.6 T26 reading order: a `TJ` kern moves the pen without appearing in
                // `/Widths`, so the measured seam shows a *negative* gap that is not a
                // mis-measure — the Maastricht `T`/`est` seam is exactly its `-1.227pt` kern.
                // When the grid also places the next glyph in the very next slot, the two are
                // one laid-out line. Bounded by the same window as a positive gap, so a real
                // overlap still refuses, and never applied to a positive gap, where the
                // classic window is already the whole answer.
                || (gap < 0.0
                    && gap >= -gap_tolerance(head.font_size, space)
                    && reads_on_from_grid(head_span, next_span))
                || {
                    // P2.5 T25: both fragments already carry char-grid spans (P2.4.4 T24) and
                    // sit on one exact baseline — the grid re-adjudicated this seam when it
                    // refit the fragments with per-character advances. Re-measuring the seam
                    // with the font's own (absent) metrics returns a phantom gap far outside
                    // any window — the Maastricht `an` bug measured 55pt between two glyphs
                    // PDFium drew 6.5pt apart — so the remaining question is whether the chain
                    // still runs rightward: the next span must not sit left of the head's.
                    // Only a metrics-less seam takes this exit: a measurable seam is already
                    // adjudicated by the classic window above (the Maastricht font publishes
                    // no metrics; the T22 orphan's embedded subset does, and its deliberate
                    // kern keeps its protection).
                    // P2.6 T26: bounded by one em. The escape exists for a grid that
                    // mis-measures a seam, not for a seam that is genuinely far apart — the
                    // bullet column of a list sits ~1.5em left of its text, and joining it
                    // would make the marker part of the user's sentence.
                    head.advance_exact.is_none()
                        && match (head_span, next_span) {
                            (Some(head_span), Some(next_span)) => {
                                next_span.x0 >= head_span.x0
                                    && next_span.x0 - head_span.x1 <= head.font_size
                            }
                            _ => false,
                        }
                }
        }
}

/// True when the character grid places the next fragment's first glyph immediately after the
/// head's last one — at most one slot between them, which is the generated space PDFium
/// inserts at a kern (P2.6 T26).
fn reads_on_from_grid(head_span: Option<CharSpan>, next_span: Option<CharSpan>) -> bool {
    match (head_span, next_span) {
        (Some(head_span), Some(next_span)) => {
            next_span.first > head_span.first
                && next_span.first <= head_span.last + 2
                && next_span.x0 >= head_span.x0
                && next_span.x1 > head_span.x1
        }
        _ => false,
    }
}

/// A group of consecutive fragments the picker presents as one run (P2.4.1 T18).
struct RunGroup {
    first: usize,
    len: usize,
    /// For each seam after the head, whether PDFium reconstructed a **word space** there
    /// (P2.6 T26 item 4). `len - 1` entries, indexed by the fragment to the left of the seam.
    /// Empty means "no seam carries a space", the ordinary case.
    seams: Vec<bool>,
}

impl RunGroup {
    fn new(first: usize, len: usize) -> Self {
        Self {
            first,
            len,
            seams: Vec::new(),
        }
    }
}

/// Groups consecutive paired fragments into merged runs (P2.4.1 T18/T19 / P2.4.2 T22).
///
/// A group starts at any paired run and extends greedily while the next run is paired with
/// **strong** confidence and satisfies [`mergeable`]. Weak pairs are deliberately left on
/// their own: they are the pairs whose geometry is least certain, and folding two of them
/// into one editable run would make the merged width — the number the width gate refuses on —
/// more speculative than the single-run number it replaces.
///
/// The scan is ordered and strictly consecutive: a run that is not on the same baseline, or a
/// run with no box at all, ends the group. That is what keeps a merge from reaching across a
/// line break or past an address the picker refused.
fn group_runs(
    runs: &[RawRun],
    pairs: &[Option<Pair>],
    rects: &[crate::editor::runmetrics::PdfiumRun],
    grid: &crate::editor::runmetrics::PdfiumCharGrid,
) -> Vec<RunGroup> {
    let mut groups = Vec::new();
    let mut index = 0;
    while index < runs.len() {
        // An unpaired run is still *reported* — the picker must show that it exists and name
        // why it cannot be edited (T21) — it simply cannot merge with anything.
        let mut len = 1;
        let mut seams: Vec<bool> = Vec::new();
        if pairs[index].is_some() {
            while index + len < runs.len() {
                let next = pairs[index + len];
                let head_span = pairs[index + len - 1].and_then(|pair| pair.span);
                let ready = match next {
                    Some(pair) => match pair.confidence {
                        PairConfidence::Strong => true,
                        // P2.5 T25: a fragment the grid paired only `Weak`ly may still extend
                        // the chain when the grid's own evidence is complete — it located the
                        // fragment's text inside its smallest box, contiguously after the
                        // head's span. On a metrics-less font this is the *only* pairing the
                        // tail of a line gets (the Maastricht `an`), and refusing it strands
                        // the user's text as an editable singleton mid-line.
                        PairConfidence::Weak => {
                            // The T22 orphan — a tail the grid paired to a line-sized box
                            // when the font *has* metrics — keeps O1's protection: its Weak
                            // demotion is the refusal the width gate stands on, so a
                            // measurable head never extends onto it. On a metrics-less font
                            // (no font metrics at all) the grid chain is the only measurement
                            // there is, and refusing it strands the user's text (T25).
                            runs[index + len - 1].advance_exact.is_none()
                                && pair.smallest_containing
                                && match (head_span, pair.span) {
                                    (Some(head_span), Some(span)) => {
                                        span.first > head_span.first
                                            && (head_span.last + 1..=head_span.last + 2)
                                                .contains(&span.first)
                                    }
                                    _ => false,
                                }
                        }
                    },
                    None => false,
                };
                if !ready {
                    break;
                }
                // O-Chain-2: the widened gap is allowed only when PDFium's reconstructed text
                // has a real space at this seam. That space hides in a *shared* box for a
                // producer that drew it as a `0x20`; at a kern seam there is no shared box, so
                // the grid's generated space is the equivalent evidence (T26 item 4).
                // Two distinct questions, and keeping them apart matters. `widened` says the
                // seam may use the wide gap window (O-Chain-2); `word_space` says the page
                // shows two words here, which also earns a separator and the seam's width.
                // The shared-box predicate is true all over an ordinary line -- one PDFium box
                // per line contains a space somewhere -- so it must never add a separator.
                let widened = space_at_boundary(index + len - 1, index + len, pairs, rects);
                let word_space =
                    seam_is_word_space(index + len - 1, index + len, runs, pairs, grid);
                // P2.4.3 T23b: the gap is char-grid measured when both spans are available.
                let head_span = pairs[index + len - 1].and_then(|pair| pair.span);
                let next_span = next.and_then(|pair| pair.span);
                if !mergeable(
                    &runs[index + len - 1],
                    &runs[index + len],
                    widened || word_space,
                    head_span,
                    next_span,
                ) {
                    break;
                }
                seams.push(word_space);
                len += 1;
            }
        }
        groups.push(RunGroup {
            first: index,
            len,
            seams,
        });
        index += len;
    }
    groups
}

/// The run's own measured span in points, or `None` when its font carries no in-file metrics
/// (P2.4.2 T22).
///
/// The span is measured with the same Stage-2 machinery the walker uses: AFM for a standard-14
/// font, `hmtx` via `ttf-parser` for an embedded program. It is never a box width — that is the
/// whole point of T22 — and never an approximation, because an approximation is exactly what
/// opened the 0.4.1 hole.
fn measured_span(document: &Document, page: u32, run: &RawRun) -> Option<f32> {
    let page_id = page_id(document, page).ok()?;
    let metrics = crate::editor::substitute::FontMetrics::resolve(document, page_id, &run.font_key);
    metrics.advance(&run.text, run.font_size)
}

/// The group's own measured span in points, or `None` when no fragment's span is measurable
/// (P2.4.2 T22 / P2.4.3 T23a).
///
/// A group is a set of fragments laid end to end, so its span is the sum of their spans (their
/// own advances, not the box they happen to share) — for the ordinary single-fragment case this
/// is just that fragment's span.
///
/// **Char-grid first** (P2.4.3 T23a): each fragment's span is the union of its own characters'
/// advance boxes, read off the rendered page. That sum is measured for every font class,
/// including the embedded subsets whose program carries no metrics — which is the Maastricht
/// case that previously had no measurable span at all. Only when some non-empty fragment could
/// not be located in the grid do the per-fragment **in-file** metrics take over, and only when a
/// fragment has neither does the group report no span, exactly as P2.4.2 did (T23d).
///
/// The union of the group's *box* is never used: a box may be a whole line the group only
/// occupies part of, which is the 0.4.1 hole.
///
/// True when the group's union box is wide because **the group's own chain** left fragments
/// behind in it (P2.5 T25).
///
/// A metrics-less line keeps its `Strong` prefix together while the grid paired its tail only
/// weakly (or not at all); the renderer still drew that tail in the box, so the box outruns
/// the group by exactly the text still to come from the same operation. The fragments after
/// the group — up to the end of the operation, stopping at the next `Strong`-paired fragment
/// (a chain that stopped on merit is the classic T22 case and keeps its refusal) — identify
/// the case: when each is unpaired or a `Weak` pair, the box is the line the group belongs to,
/// not a neighbour's ink.
fn shared_box_is_own_chain(runs: &[RawRun], pairs: &[Option<Pair>], group: &RunGroup) -> bool {
    let last = group.first + group.len;
    let own_tail: Vec<_> = runs[last..]
        .iter()
        .zip(pairs[last..].iter())
        .take_while(|(run, _)| run.id.op_index == runs[group.first].id.op_index)
        .collect();
    // A group the operation *ends* with has no tail to explain a line-sized box: whatever the
    // box is, it is not the group's chain continuing — the suspicion stands (T22 orphan).
    if own_tail.is_empty() {
        return false;
    }
    own_tail.iter().all(|(_, pair)| match pair {
        None => true,
        Some(pair) => pair.confidence == PairConfidence::Weak,
    })
}

fn group_span(
    document: &Document,
    page: u32,
    runs: &[RawRun],
    pairs: &[Option<Pair>],
    group: &RunGroup,
) -> Option<f32> {
    let mut grid_span = 0.0_f32;
    let mut grid_measurable = false;
    let mut grid_complete = true;

    let mut metric_span = 0.0_f32;
    let mut metric_complete = true;
    let mut metric_measurable = false;

    for offset in 0..group.len {
        let run = &runs[group.first + offset];
        // An emptied tail fragment (a cleared operand) contributes nothing and needs no metric;
        // its bytes may be unmapped once the head carries the whole replacement.
        if run.text.is_empty() {
            continue;
        }
        match pairs[group.first + offset].and_then(|pair| pair.span) {
            Some(span) => {
                grid_span += span.width();
                // P2.6 T26 item 4: consecutive spans abut, so summing them drops the seam
                // itself. When PDFium reconstructed a word space at this seam, the page's own
                // advance across it is real width the quota must include -- otherwise the gate
                // measures a narrower line than the reader sees and accepts a replacement the
                // page cannot hold.
                if offset > 0 && group.seams.get(offset - 1).copied().unwrap_or(false) {
                    if let Some(head) = pairs[group.first + offset - 1].and_then(|pair| pair.span) {
                        grid_span += span.x0 - head.x1;
                    }
                }
                grid_measurable = true;
            }
            None => grid_complete = false,
        }

        // The in-file metric is only needed in the fallback, but is cheap and is also what the
        // suspicion test compares against, so it is resolved for every non-empty fragment. A
        // single fragment with no metric makes the *sum* unusable, so the flag is only ever
        // cleared, never re-set by a later fragment (which would leave a partial sum).
        match measured_span(document, page, run) {
            Some(width) => {
                metric_span += width;
                metric_measurable = true;
            }
            None => metric_complete = false,
        }
    }

    // A sheared frame cannot be measured from the grid: PDFium's boxes are axis-aligned in
    // page space, so they carry the shear's `|shear| x glyph height` in their width. The span
    // would be a *page* extent, not an advance, and the quota would grow with the shear angle
    // — measured 124.88pt for a 114.67pt line at 20 degrees. The in-file metric is exact, and
    // the advance axis converts it below.
    let frame_orthogonal = runs[group.first].frame.is_orthogonal();
    if grid_measurable && grid_complete && frame_orthogonal {
        return Some(grid_span);
    }
    if metric_measurable && metric_complete {
        // P2.7.4: `metric_span` is a **text-space** sum (font metrics at `font_size`), while
        // the grid path above is **page space**. They coincide only under an identity CTM, so
        // the fallback must be carried through the transform or a scaled run would compare a
        // text-space budget against a page-space replacement. No uniform scale means no honest
        // conversion; report unmeasurable rather than pick one.
        let scale = runs[group.first].page_scale?;
        return Some(metric_span * scale);
    }
    None
}

/// The union of a group's rendered boxes.
fn union_rect(
    group: &RunGroup,
    pairs: &[Option<Pair>],
    rects: &[crate::editor::runmetrics::PdfiumRun],
) -> Option<crate::editor::geometry::PdfRect> {
    let mut union: Option<crate::editor::geometry::PdfRect> = None;
    for offset in 0..group.len {
        let pair = pairs[group.first + offset]?;
        let rect = rects.get(pair.rect)?;
        let candidate = crate::editor::geometry::PdfRect {
            x0: rect.x0,
            y0: rect.y0,
            x1: rect.x1,
            y1: rect.y1,
        };
        union = Some(match union {
            None => candidate,
            Some(current) => crate::editor::geometry::PdfRect {
                x0: current.x0.min(candidate.x0),
                y0: current.y0.min(candidate.y0),
                x1: current.x1.max(candidate.x1),
                y1: current.y1.max(candidate.y1),
            },
        });
    }
    union
}

/// Describes one run or merged group (P2.4.1 T18/T20 / P2.4.2 T22).
fn describe_group(
    document: &Document,
    page: u32,
    runs: &[RawRun],
    pairs: &[Option<Pair>],
    rects: &[crate::editor::runmetrics::PdfiumRun],
    group: &RunGroup,
) -> Result<PageTextRun, AppError> {
    // T20: every fragment is gated *before* it is merged, and the merged run inherits the
    // first refusal any fragment met. A gate is never weakened by joining fragments.
    let mut fragments = Vec::with_capacity(group.len);
    let mut refused: Option<Admissibility> = None;
    for offset in 0..group.len {
        let run = &runs[group.first + offset];
        let pair = pairs[group.first + offset];
        let described = describe_single(document, page, run, pair, rects)?;
        if !described.admissibility.editable && refused.is_none() {
            refused = Some(described.admissibility.clone());
        }
        fragments.push(described);
    }

    let head = &fragments[0];
    // P2.6 T26 item 4: a seam PDFium reconstructed as a word space is shown as one. The
    // fragments' bytes have no `0x20` there (the space lived in the kern), but the page reads
    // as two words, and the picker must agree with the page. Only the display text gains the
    // separator -- `EditRequest::expected` stays the operands' bytes, because that is what the
    // write path will find in the content stream and re-validate.
    let joined: String = fragments
        .iter()
        .enumerate()
        .map(|(offset, fragment)| {
            if offset > 0 && group.seams.get(offset - 1).copied().unwrap_or(false) {
                format!(" {}", fragment.text)
            } else {
                fragment.text.clone()
            }
        })
        .collect();
    let rect = union_rect(group, pairs, rects);

    // A refusal anywhere in the group refuses the whole run, naming the same gate and reason
    // as the fragment that failed. When the head paired but a later fragment did not, the
    // merged run has no box either (`union_rect` returns `None`), so it is refused with the
    // same T21 prose.
    let mut admissibility = match refused {
        Some(verdict) => verdict,
        None if rect.is_none() => Admissibility::refused_with(Gate::RunMismatch, UNPAIRED_MESSAGE),
        None => head.admissibility.clone(),
    };

    // P2.4.2 T22 / P2.4.3 T23c: the width quota walks a preference order — the char-grid span,
    // then the font-metric span, then the box for a strong pair whose box is ≈ the span it
    // measures (the ordinary merged run), then refusal. Nothing is weakened: a box is only ever
    // trusted when it agrees with a real span, so a box that may be a whole line never supplies
    // the number the gate compares against. A measurably line-sized box is *box-suspicious*:
    // flagged weak, its quota its own span, so a replacement too wide for the run refuses quoting
    // that span rather than the line.
    let span = group_span(document, page, runs, pairs, group);
    let head_pair = pairs[group.first];
    // P2.7.4: a box's extent is read along the run's own advance axis, never the page's `x`.
    let group_frame = runs[group.first].frame;
    let box_width = if head_pair.is_some_and(|pair| pair.confidence == PairConfidence::Strong)
        && shared_box_is_own_chain(runs, pairs, group)
    {
        // P2.5 T25: the union box is the group's own line even though the renderer parked tail
        // fragments the merge gates left outside on top of it. Feeding the line-sized union to
        // the quota would flag the merged run suspicious (and demote it to weak) for ink that
        // is not a neighbouring line's — so the box never enters the quota comparison.
        None
    } else {
        rect.map(|rect| {
            let (lo, hi) = pdf_rect_along(&rect, group_frame);
            hi - lo
        })
    };
    let group_strong = head_pair.is_some_and(|pair| pair.confidence == PairConfidence::Strong);
    let smallest_containing = head_pair.is_some_and(|pair| pair.smallest_containing);
    let (width, box_suspicious) =
        match resolve_quota(span, box_width, smallest_containing, group_strong) {
            Quota::Box(box_width) => (Some(box_width), false),
            Quota::Span { width, suspicious } => (Some(width), suspicious),
            Quota::Unmeasurable => {
                if admissibility.editable {
                    admissibility =
                        Admissibility::refused_with(Gate::FitsWidth, UNMEASURABLE_WIDTH_MESSAGE);
                }
                (None, true)
            }
        };

    // The group's confidence is its weakest member. A merged run is only ever assembled from
    // strong pairs, so for a group this is the head's confidence; for an unpaired singleton it
    // is `None`. A box-suspicious pair is reported weak: its box cannot be trusted as a match.
    let mut confidence = Some(PairConfidence::Strong);
    for offset in 0..group.len {
        match pairs[group.first + offset] {
            None => confidence = None,
            Some(pair) if pair.confidence == PairConfidence::Weak => {
                if confidence.is_some() {
                    confidence = Some(PairConfidence::Weak);
                }
            }
            Some(_) => {}
        }
    }
    if box_suspicious && confidence.is_some() {
        confidence = Some(PairConfidence::Weak);
    }

    Ok(PageTextRun {
        run_id: head.run_id.clone(),
        text: joined,
        operator: head.operator.clone(),
        font_key: head.font_key.clone(),
        font_name: head.font_name.clone(),
        font_size: head.font_size,
        rect,
        // O1 (§4) / T22: the width gate measures the run's own span, and the refusal quotes this
        // as the old width. The merged union box supplies it only when box ≈ span.
        width,
        box_suspicious,
        admissibility,
        pair_confidence: confidence,
        fragment_count: group.len,
        // O-Pair-3: only a genuinely merged run carries the second display level; a single
        // run's own fields already describe its operand.
        mcids: {
            let mut mcids = Vec::new();
            for fragment in &fragments {
                for mcid in &fragment.mcids {
                    if !mcids.contains(mcid) {
                        mcids.push(*mcid);
                    }
                }
            }
            mcids
        },
        fragments: if group.len > 1 { fragments } else { Vec::new() },
        actual_text_preserved: true,
    })
}

/// Builds the picker's run list for a page, pairing lopdf addresses with PDFium geometry
/// **by position** (P2.4.1 T17) and walking each run in PDFium's character grid for its own
/// measured span (P2.4.3 T23a).
///
/// The 0.4.0 defect was pairing by decoded-text equality: Word/PowerPoint emit a `Tj` per
/// kerning group or a `TJ` per glyph, so a lopdf "run" is a fragment while a PDFium run is a
/// whole word or line. The texts virtually never matched, and every run was refused. Pairing
/// by the text-space origin the run was shown at is segmentation-independent (T17), and the
/// merge phase (P2.4.1 T18) uses the same pairing to fold fragments back into word-ish runs.
///
/// A run with no plausible rendered box keeps its address and gates but cannot be offered:
/// without geometry the user cannot see what they are picking, and without a measured width
/// the write path cannot evaluate gate (d). It is refused **naming that reason** (T21).
pub fn describe_runs(
    document: &Document,
    page: u32,
    pdfium_runs: &[crate::editor::runmetrics::PdfiumRun],
    grid: &crate::editor::runmetrics::PdfiumCharGrid,
) -> Result<Vec<PageTextRun>, AppError> {
    let page_id = page_id(document, page)?;
    let runs = textlocate::locate_runs(document, page_id)?;

    // Pair every run independently: several lopdf fragments may legitimately sit inside one
    // PDFium box, which is precisely the fragmentation this phase exists for. Nothing is
    // consumed, so a shared box is not a conflict.
    let baselines = box_baselines(pdfium_runs, grid);
    let mut pairs: Vec<Option<Pair>> = runs
        .iter()
        .map(|run| pair_run(run, pdfium_runs, &baselines, grid))
        .collect();

    // P2.4.4 T24: re-derive each fragment's span from the characters *it* occupies inside its
    // paired object, by character alignment. This replaces the drifting text-space anchor for
    // every fragment whose object window can be located and whose characters match; a fragment
    // that fails either check keeps the T23a `locate_span` result. Only `Pair::span` changes —
    // every predicate that consumes it is untouched.
    assign_object_spans(&runs, &mut pairs, pdfium_runs, grid);

    // P2.5 T25b: a line-sized box's character window can hold more than the operation that
    // drew into it, so the per-box walk may hand an operand characters that sit elsewhere on
    // the line. Operands of one operation are drawn consecutively, so their spans must run
    // rightward; when they do not, the operation's own located window is the authority.
    resync_straddled_op_spans(&runs, &mut pairs, pdfium_runs, grid);

    let mut described = Vec::new();
    for group in group_runs(&runs, &pairs, pdfium_runs, grid) {
        // P2.4.2 T22: a merged group whose union box is line-sized for its own span is not a
        // merge — its fragments do not fill the box they share, so the box is a line the group
        // only occupies part of. Split into singletons, each measured by its own span.
        if group.len > 1
            && group_box_suspicious(document, page, &runs, &pairs, pdfium_runs, &group)
            && !shared_box_is_own_chain(&runs, &pairs, &group)
        {
            for offset in 0..group.len {
                let singleton = RunGroup::new(group.first + offset, 1);
                described.push(describe_group(
                    document,
                    page,
                    &runs,
                    &pairs,
                    pdfium_runs,
                    &singleton,
                )?);
            }
            continue;
        }
        described.push(describe_group(
            document,
            page,
            &runs,
            &pairs,
            pdfium_runs,
            &group,
        )?);
    }

    Ok(described)
}

/// The T21 refusal message for an editable run with no rendered box to pair with.
pub const UNPAIRED_MESSAGE: &str = "no matching rendered box on the page; \
     select a narrower range, or use the annotation tools to add a note \
     (gate: run-mismatch)";
fn describe_single(
    document: &Document,
    page: u32,
    run: &RawRun,
    pair: Option<Pair>,
    rects: &[crate::editor::runmetrics::PdfiumRun],
) -> Result<PageTextRun, AppError> {
    let gates = resolve_gates(document, page, run)?;
    let mut verdict = font_admissibility(&gates);

    let matched = pair.and_then(|pair| rects.get(pair.rect).map(|rect| (pair, rect)));
    if matched.is_none() && verdict.editable {
        // The font gates passed, but there is no box for this run: the address is real while
        // its geometry is not. T21 requires the refusal to *name* that, not merely refuse.
        verdict = Admissibility::refused_with(Gate::RunMismatch, UNPAIRED_MESSAGE);
    }

    Ok(PageTextRun {
        run_id: run.id.clone(),
        text: run.text.clone(),
        operator: run.operator.clone(),
        font_key: String::from_utf8_lossy(&run.font_key).into_owned(),
        font_name: matched
            .map(|(_, rect)| rect.font_name.clone())
            .unwrap_or_default(),
        font_size: matched
            .map(|(_, rect)| rect.font_size)
            .unwrap_or(run.font_size),
        rect: pair.and_then(|pair| rects.get(pair.rect)).map(|rect| {
            crate::editor::geometry::PdfRect {
                x0: rect.x0,
                y0: rect.y0,
                x1: rect.x1,
                y1: rect.y1,
            }
        }),
        // The *box* width is what a display fragment shows. T22 replaces this with the run's
        // own span on the top-level entry (`describe_group`); a fragment nested inside a merged
        // run is display-only and keeps the box, exactly as the overlay draws it.
        width: pair
            .and_then(|pair| rects.get(pair.rect))
            .map(|rect| rect.width),
        box_suspicious: false,
        admissibility: verdict,
        pair_confidence: pair.map(|pair| pair.confidence),
        fragment_count: 1,
        fragments: Vec::new(),
        actual_text_preserved: true,
        mcids: run
            .marked_content
            .iter()
            .filter_map(|marked| marked.mcid)
            .collect(),
    })
}

/// How a run's width-gate old width was resolved (P2.4.2 T22).
enum Quota {
    /// A strong pair whose box is ≈ the run's own span: the box *is* its ink, so the user's
    /// expectation is measured directly.
    Box(f32),
    /// The run's own measured span. `suspicious` when the paired box was line-sized.
    Span { width: f32, suspicious: bool },
    /// No in-file metric to measure with: the box cannot be trusted, so the run refuses.
    Unmeasurable,
}

/// True when a group's union box is line-sized for the group's own span (P2.4.2 T22).
///
/// A *group* is box-suspicious when its fragments share a box far wider than they tile — the
/// 0.4.1 chain-break orphan, whose only box was the whole line. Per-fragment sharing is normal
/// (a per-glyph `TJ`'s fragments legitimately share the word's box, which they tile); only the
/// whole-group test tells a line box from a word box.
fn group_box_suspicious(
    document: &Document,
    page: u32,
    runs: &[RawRun],
    pairs: &[Option<Pair>],
    rects: &[crate::editor::runmetrics::PdfiumRun],
    group: &RunGroup,
) -> bool {
    let span = group_span(document, page, runs, pairs, group);
    let frame = runs[group.first].frame;
    let box_width = union_rect(group, pairs, rects).map(|rect| pdf_rect_along(&rect, frame));
    let head_pair = pairs[group.first];
    let strong = head_pair.is_some_and(|pair| pair.confidence == PairConfidence::Strong);
    let smallest_containing = head_pair.is_some_and(|pair| pair.smallest_containing);
    matches!(
        resolve_quota(
            span,
            box_width.map(|(lo, hi)| hi - lo),
            smallest_containing,
            strong,
        ),
        Quota::Span {
            suspicious: true,
            ..
        }
    )
}

/// Resolves the width-gate old width from the best available source (P2.4.2 T22 / P2.4.3 T23c).
///
/// The preference order is exactly T23c's:
///
/// 1. **`span`** — the char-grid span, else the font-metric span (the caller's `group_span`
///    preference, T23a/T23d). Always the quota when it exists.
/// 2. **`box`** — the strongest pair's box, supplied only when the group has **no** span *and*
///    the box is the **smallest** containing box (`smallest_containing`), and is measurably
///    no wider than a strong pair's own ink would allow. This is the case T23c names: a strong
///    pair whose box is the smallest containing one restores the 0.4.1 `course`/`online` path
///    for a font the renderer drew but the file cannot measure.
/// 3. **refuse** — [`Quota::Unmeasurable`], and the caller refuses rather than trusting a box
///    that may be a whole line (the safe direction, unchanged from P2.4.2).
///
/// A line-sized box never reaches clause 2: it fails `smallest_containing` whenever a smaller
/// box also contains the run, and the `BOX_SPAN_SLACK` guard rejects the rest. A box is only
/// ever `suspicious` when a span exists to compare against, which is why the flag is `false` in
/// the box-quota branch.
///
/// `box_measure` is the same measurement the suspicion test uses, passed as a number so the
/// branch does not recompute the font's metrics.
fn resolve_quota(
    span: Option<f32>,
    box_width: Option<f32>,
    smallest_containing: bool,
    strong: bool,
) -> Quota {
    match span {
        Some(span) => {
            let suspicious = box_width.is_some_and(|box_w| box_w > span * BOX_SPAN_SLACK);
            Quota::Span {
                width: span,
                suspicious,
            }
        }
        // P2.7.4 Q2: the box passed in here is already projected onto the run's advance axis
        // (`pdf_rect_along`), so it is a width in the same sense the span is. For a turned run
        // its page `x` extent would be the glyph height - 18.12pt against an advance of
        // 114.67pt - which is why the projection, not a horizontal-only rule, is what makes
        // this number trustworthy.
        //
        // Limitation: PDFium's box is axis-aligned in page space, so a skew (not a pure
        // rotation) inflates the projected extent by up to the angle's factor. This path is a
        // fallback used only when no span could be located; `BOX_SPAN_SLACK` absorbs the
        // difference at the angles a page realistically uses.
        None => match box_width {
            Some(box_width) if strong && smallest_containing => Quota::Box(box_width),
            _ => Quota::Unmeasurable,
        },
    }
}

/// One further fragment of a merged run, as the picker knows it (P2.4.1 T18).
///
/// The head fragment travels as `EditRequest::run_id` + `expected`; every following fragment
/// travels here, with the text the picker showed so the write path can re-validate it (T4).
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FragmentRef {
    pub run_id: RunId,
    pub text: String,
}

/// The request to edit one run (or one merged run, with `fragments` filled).
pub struct EditRequest<'a> {
    /// 0-based page index.
    pub page: u32,
    /// The head run the user picked, by content-stream address (T4).
    pub run_id: RunId,
    /// The head fragment's text the user was shown. Re-validated against the bytes at write
    /// time (T4).
    pub expected: String,
    /// The replacement text.
    pub replacement: String,
    /// The run's measured advance width in points (PDFium, read-only). For a merged run this is
    /// the **union** box's width (O1/§4).
    pub old_width: f32,
    /// The run's font size, so MECH-A can measure the substitute's width itself (T13).
    pub font_size: f32,
    /// The O-ST2-4 toggle: when false, a run whose font cannot set the replacement refuses
    /// (`SUBSTITUTE_REFUSED`) instead of being switched to a standard-14 font.
    pub allow_substitution: bool,
    /// The remaining fragments of a merged run, head first after the head (P2.4.1 T18). Empty
    /// for an ordinary single-operand edit.
    pub fragments: Vec<FragmentRef>,
    /// Further whole runs the user selected alongside the head (P2.6 T26). Empty for an
    /// ordinary pick. Their fragments (if they are merged runs) must be in `fragments`.
    pub range: Vec<FragmentRef>,
    pub measure: WidthMeasure<'a>,
}

/// What an edit actually did, so the caller can surface the substitution note (T10) and
/// fold the correct inverse into the undo stack (T5/T16).
#[derive(Debug)]
pub struct EditOutcome {
    pub inverse: ContentOperation,
    /// The substitute's `/BaseFont` when MECH-A fired, `None` for an ordinary edit.
    pub substitution: Option<String>,
    /// The disclosure sentence shown to the user when MECH-A fired (T10).
    pub note: Option<String>,
    /// False when the run sat under an `/ActualText` that could not be updated (P2.7.1 T30).
    pub actual_text_preserved: bool,
}

/// Whether the run's selection ends a word, so the fragments after it really are the rest of
/// the line (P2.8 R-6, A10).
///
/// `false` means the tail continues **this** word: moving it would visibly duplicate or orphan
/// glyphs. The refusal is the honest answer there — a merged edit is the machinery for editing
/// inside a word, and it is reached by selecting the whole word.
fn ends_a_word(run: &RawRun, runs: &[RawRun]) -> bool {
    if run.text.ends_with(char::is_whitespace) || run.text.is_empty() {
        return true;
    }
    // The next fragment of the same array, in content order. There are no PDFium spans on this
    // path, so the seam cannot be measured the way the merge rule measures it (which knows
    // whether the reader reconstructed a space at the boundary). The **wider** window is used
    // instead — the one for a boundary that does carry a space — because the two errors are not
    // equal: too narrow a window calls a same-word seam a word break and reflows into it, which
    // is the visible duplicate this function exists to prevent; too wide a window declines a
    // real word break, and the user gets the width refusal instead of a reflow.
    let Some(next) = runs
        .iter()
        .filter(|candidate| {
            candidate.id.op_index == run.id.op_index
                && candidate.id.xobject_path == run.id.xobject_path
                && candidate.id.operand_path.first() == run.id.operand_path.first()
                && candidate.baseline() == run.baseline()
        })
        .filter(|candidate| candidate.id.operand_path > run.id.operand_path)
        .min_by_key(|candidate| candidate.id.operand_path.clone())
    else {
        // Nothing after it in this array: the last fragment ends the line, where a wider
        // replacement simply extends the line and there is no tail to displace.
        return true;
    };
    let gap = next.origin.0 - (run.origin.0 + run.advance);
    gap > gap_tolerance(run.font_size, true)
}

/// P2.8 R-6 (A10): write a replacement that is wider than its run's own advance, by moving the
/// rest of the line and nothing else.
///
/// Returns `Ok(None)` when the run is not a reflow case at all — not one fragment of a `TJ`
/// array, or no tail to move — so `edit()` can report the width gate's own refusal, which is the
/// remedy the user can act on. Returns `Err` only for a genuine write failure.
///
/// The refusal rules (R1, R4, R5, R6, R8b, R10b) live in [`crate::editor::reflow`] and are reused
/// unchanged: this function decides *whether* a reflow applies, never *whether it is allowed*.
fn try_reflow(
    document: &mut Document,
    request: &EditRequest<'_>,
    runs: &[RawRun],
    run: &RawRun,
) -> Result<Option<EditOutcome>, AppError> {
    if run.operator != "TJ" || request.run_id.operand_path.len() < 2 {
        return Ok(None);
    }

    // The selection must end where a **word** ends, or the tail is not "the rest of the line"
    // but the rest of this word. Editing `H` in `Hi` and pushing `i` right leaves the `i` where
    // the user can see it — a duplicated letter and a gap, which is worse than the refusal.
    //
    // Two ways a fragment ends a word: its own text ends in whitespace (the space is part of the
    // selection, which is how `ALPHA ` is written), or the seam to the next fragment is wider
    // than the merge tolerance, so the next fragment is already a separate word.
    if !request.replacement.is_empty() && !ends_a_word(run, runs) {
        return Ok(None);
    }

    // The reflow resolves the page's own content box (R3), so the number it is judged by is the
    // one the user's page actually has.
    let page_id = textlocate::page_id(document, request.page)?;
    let (content, applied) = match crate::editor::reflow::reflow_line_within_content_box(
        document,
        request.page,
        page_id,
        runs,
        &request.run_id,
        &request.replacement,
    ) {
        Ok(applied) => applied,
        // A rule refusal is not a reflow: fall back to the gate's message, which names a remedy.
        Err(_) => return Ok(None),
    };

    // The reflow returns the edited level rather than writing it, so the write happens here —
    // once, after the arithmetic, exactly as `apply_merged` does for a byte edit.
    textlocate::write_level(document, page_id, &run.id.xobject_path, &content)?;

    let inverse = ContentOperation {
        page: request.page,
        // A vector leg has no operand path; `op_index` and the recorded length are its address.
        op_index: applied.operation.op_index,
        operand_path: Vec::new(),
        old_bytes: Vec::new(),
        new_bytes: Vec::new(),
        font_swap: None,
        also: Vec::new(),
        ops: Some(crate::editor::textlocate::OpVector {
            old_stream: crate::editor::reflow::encode(&applied.operation.old_ops),
            new_stream: crate::editor::reflow::encode(&applied.operation.new_ops),
        }),
        property_clone: None,
        xobject_path: applied.operation.xobject_path.clone(),
        xobject_clones: Vec::new(),
    };

    Ok(Some(EditOutcome {
        inverse,
        substitution: None,
        note: None,
        actual_text_preserved: true,
    }))
}

/// P3.13.2: writes a replacement that overflows its line across the end-of-line boundary.
///
/// Only reached when the line-level reflow refused and the user chose "extend onto the
/// following line". The write touches both lines in one pass and records one vector inverse,
/// so the edit stays one undo. A shape or room refusal names the rule and writes nothing.
fn try_extend(
    document: &mut Document,
    request: &EditRequest<'_>,
    runs: &[RawRun],
    run: &RawRun,
) -> Result<Option<EditOutcome>, AppError> {
    if !request.replacement.is_empty() && !ends_a_word(run, runs) {
        return Err(AppError::TextRunNotEditable(format!(
            "this replacement continues the word after it, so it cannot be extended onto the \
             following line; select a narrower range, or use the annotation tools to add a note \
             (gate: {})",
            Gate::FitsWidth.name()
        )));
    }

    let page_id = textlocate::page_id(document, request.page)?;
    let (content, applied) = crate::editor::reflow::reflow_across_lines_within_content_box(
        document,
        request.page,
        page_id,
        runs,
        &request.run_id,
        &request.replacement,
    )?;
    textlocate::write_level(document, page_id, &run.id.xobject_path, &content)?;

    let inverse = ContentOperation {
        page: request.page,
        // The vector leg spans both edited operations (one edit, one undo).
        op_index: applied.operation.op_index,
        operand_path: Vec::new(),
        old_bytes: Vec::new(),
        new_bytes: Vec::new(),
        font_swap: None,
        also: Vec::new(),
        ops: Some(crate::editor::textlocate::OpVector {
            old_stream: crate::editor::reflow::encode(&applied.operation.old_ops),
            new_stream: crate::editor::reflow::encode(&applied.operation.new_ops),
        }),
        property_clone: None,
        xobject_path: applied.operation.xobject_path.clone(),
        xobject_clones: Vec::new(),
    };

    Ok(Some(EditOutcome {
        inverse,
        substitution: None,
        note: None,
        actual_text_preserved: true,
    }))
}

/// P3.13.4: extends a merged run's replacement onto the following line.
///
/// The merged run is the picker's joined group: the head fragment and every tail fragment are
/// replaced by one text, so the old tail does not survive on line 1. The split prefix goes into
/// the head fragment, the tail fragments are cleared, and the remainder is prepended to the
/// following line. One vector inverse covers every affected operation, so undo is one leg.
fn try_extend_merged(
    document: &mut Document,
    request: &EditRequest<'_>,
    runs: &[RawRun],
    run: &RawRun,
    all_runs: &[RawRun],
) -> Result<Option<EditOutcome>, AppError> {
    // The merged run ends where its last fragment ends; it must end a word.
    let last_id = request
        .fragments
        .iter()
        .map(|fragment| &fragment.run_id)
        .next_back()
        .unwrap_or(&request.run_id);
    let last = all_runs
        .iter()
        .find(|candidate| candidate.id == *last_id)
        .unwrap_or(run);
    if !request.replacement.is_empty() && !ends_a_word(last, all_runs) {
        return Err(AppError::TextRunNotEditable(format!(
            "this replacement continues the word after it, so it cannot be extended onto the \
             following line; select a narrower range, or use the annotation tools to add a note \
             (gate: {})",
            Gate::FitsWidth.name()
        )));
    }
    let page_id = textlocate::page_id(document, request.page)?;
    let tails: Vec<RunId> = request
        .fragments
        .iter()
        .map(|fragment| fragment.run_id.clone())
        .collect();
    let (content, applied) = crate::editor::reflow::reflow_merged_across_lines_within_content_box(
        document,
        request.page,
        page_id,
        runs,
        &request.run_id,
        &tails,
        &request.replacement,
    )?;
    textlocate::write_level(document, page_id, &run.id.xobject_path, &content)?;
    let inverse = ContentOperation {
        page: request.page,
        op_index: applied.operation.op_index,
        operand_path: Vec::new(),
        old_bytes: Vec::new(),
        new_bytes: Vec::new(),
        font_swap: None,
        also: Vec::new(),
        ops: Some(textlocate::OpVector {
            old_stream: crate::editor::reflow::encode(&applied.operation.old_ops),
            new_stream: crate::editor::reflow::encode(&applied.operation.new_ops),
        }),
        property_clone: None,
        xobject_path: applied.operation.xobject_path.clone(),
        xobject_clones: Vec::new(),
    };
    Ok(Some(EditOutcome {
        inverse,
        substitution: None,
        note: None,
        actual_text_preserved: true,
    }))
}

/// Applies a Stage-2 edit, returning the inverse operation for undo (T5).
///
/// Gate order (T11/T13/T14 is load-bearing):
/// 1. identity + font gates (SimpleFont, EncodingRoundTrip, RunMismatch) — as Stage 1;
/// 2. **coverage check** — if the run's own font covers the replacement, keep it (T11);
/// 3. otherwise MECH-A substitute by style-match (or refuse if the toggle is off);
/// 4. encode the replacement through the *final* font's encoding;
/// 5. **width gate with the final font's metrics** (T13): the substitute's AFM widths when
///    MECH-A fires, the caller's measured width otherwise;
/// 6. mutate through lopdf (bytes + `/Fx` swap).
pub fn edit(document: &mut Document, request: &EditRequest<'_>) -> Result<EditOutcome, AppError> {
    edit_with_fit(document, request, None)
}

/// Applies an edit, optionally choosing one of the P3.13.1 `fits-width` alternatives.
///
/// [`edit`] is the ordinary path (`fit = None`). When a fit is chosen and the replacement would
/// fail the width gate, the edit writes the scaling that makes it fit — a horizontal scale
/// (`Tz`) for [`TextFit::Shrink`], a smaller point size (`Tf`) for [`TextFit::FontSize`] — and
/// still refuses honestly when the required scale or size is below the readable floor. A fit
/// that is not needed (the replacement already fits) is ignored: the ordinary edit runs.
pub fn edit_with_fit(
    document: &mut Document,
    request: &EditRequest<'_>,
    fit: Option<TextFit>,
) -> Result<EditOutcome, AppError> {
    let page_id = textlocate::page_id(document, request.page)?;
    let runs = textlocate::locate_runs(document, page_id)?;

    let run = runs
        .iter()
        .find(|run| run.id == request.run_id)
        .ok_or_else(|| {
            AppError::TextRunNotEditable(format!(
                "that text is no longer at this position; reopen the page and try again (gate: {})",
                Gate::EncodingRoundTrip.name()
            ))
        })?;

    // T4: the run at this address must still read as what the user edited.
    if run.text != request.expected {
        return Err(AppError::TextRunMismatch);
    }

    // T4 for the merged run's tail (P2.4.1 T18): the picker's fragment list and the document's
    // must agree here too. The per-fragment byte check happens again in `apply_merged`, against
    // the content actually being written; this earlier check keeps the *addresses* honest, so a
    // stale picker entry cannot name an operand that has since become something else.
    let page_id_for_fragments = page_id;
    let all_runs = textlocate::locate_runs(document, page_id_for_fragments)?;
    for fragment in &request.fragments {
        let current = all_runs
            .iter()
            .find(|run| run.id == fragment.run_id)
            .ok_or(AppError::TextRunMismatch)?;
        if current.text != fragment.text {
            return Err(AppError::TextRunMismatch);
        }
    }

    // P2.6 T26: a selection is a range of runs. Validate it as one span before anything else
    // is measured, so a mixed-style or non-contiguous selection refuses with its own reason
    // instead of being written as a single run's replacement.
    let range_writes = validate_run_range(&all_runs, run, request)?;

    // T3/T14 (a)/(b): re-run the invariant font gates against the freshly parsed run.
    let gates = resolve_gates(document, request.page, run)?;
    let verdict = font_admissibility(&gates);
    if !verdict.editable {
        return Err(refuse(match verdict.gate.as_deref() {
            Some("encoding-round-trip") => Gate::EncodingRoundTrip,
            Some("mirrored-text") => Gate::MirroredText,
            Some("nested-xobject") => Gate::NestedXObject,
            _ => Gate::FontEncoding,
        }));
    }

    // P2.7.3 X2 (Q2/Q6): a run inside a form is edited by copying the **draw** the user
    // clicked and writing the copy's stream. The page's own stream is never touched, so an
    // `op_index` from the form's stream can never be applied to the page's (`change_page_content`
    // would land it on an unrelated operation). Cloning happens before anything is measured, so
    // a refusal leaves the document exactly as it was.
    let clones = if run.id.xobject_path.is_empty() {
        Vec::new()
    } else {
        textlocate::clone_draw(document, page_id, &run.id.xobject_path)?
    };
    let level: Vec<textlocate::XObjectStep> = clones
        .iter()
        .map(|clone| textlocate::XObjectStep {
            name: clone.new_name.clone(),
            op_index: clone.do_index,
        })
        .collect();

    // Stage 2 (T11): keep the original font when it can set the replacement; otherwise
    // MECH-A picks a standard-14 substitute. This runs BEFORE any mutation.
    //
    // P2.7.3 §6: the font is resolved at the run's own level, not the page's. A form usually
    // declares its own `/Font`, and the page may not name that resource at all — the page
    // lookup would report "no program" and substitute a face for text the original sets.
    let font = textlocate::font_dictionary_at(document, page_id, &level, &run.font_key)
        .ok_or_else(|| refuse(Gate::FontEncoding))?;
    let plan = crate::editor::substitute::plan_with_font(
        document,
        Some(&font),
        &gates.font,
        &request.replacement,
        request.allow_substitution,
    )?;

    // Step 4 (design §4): encode the replacement through the encoding that will actually
    // be in force. Keep-original uses the run's own encoding; MECH-A uses WinAnsi, which
    // the substitute declares. In both cases an unmappable character is a named refusal,
    // never a silent drop (`string_to_bytes` would drop it).
    let (new_bytes, cid) = match &plan {
        crate::editor::substitute::Plan::KeepOriginal => {
            // P2.7.5: a Type0 run is written as two-byte codes. Encoding it through lopdf's
            // one-byte machinery would treat each byte of the replacement as a code and drop
            // whatever does not map — the silent-truncation failure this arm exists to avoid.
            if let Some(cid) = crate::editor::cid::CidFont::resolve(document, &font) {
                let bytes = cid
                    .encode(&request.replacement)
                    .map_err(|refusal| AppError::TextRunNotEditable(refusal.message()))?;
                (bytes, Some(cid))
            } else {
                // A run we wrote an embedded subset for carries `uniXXXX` `/Differences`
                // names, so the mapping to write through is its `/ToUnicode`, not lopdf's
                // glyph-name resolution. Building the bytes from the same CMap we wrote is
                // also what makes the round-trip below checkable at all.
                // `/ToUnicode` wins when the font has one, because it is the mapping the
                // format defines and the one we write (MECH-B). A font without one keeps the
                // pre-P2.7.6 path unchanged, including its refusal behaviour.
                let bytes = if crate::editor::substitute::has_to_unicode(document, &font) {
                    let bytes = crate::editor::substitute::encode_simple(
                        document,
                        &font,
                        &request.replacement,
                    )
                    .ok_or_else(|| refuse(Gate::EncodingRoundTrip))?;
                    let decoded = crate::editor::substitute::decode_simple(document, &font, &bytes)
                        .ok_or_else(|| refuse(Gate::EncodingRoundTrip))?;
                    if decoded != request.replacement {
                        return Err(refuse(Gate::EncodingRoundTrip));
                    }
                    bytes
                } else {
                    let encoding = font
                        .get_font_encoding(document)
                        .map_err(|_| refuse(Gate::EncodingRoundTrip))?;
                    let bytes = encoding.string_to_bytes(&request.replacement);
                    let round_tripped = encoding
                        .bytes_to_string(&bytes)
                        .map_err(|_| refuse(Gate::EncodingRoundTrip))?;
                    if round_tripped != request.replacement {
                        return Err(refuse(Gate::EncodingRoundTrip));
                    }
                    bytes
                };
                (bytes, None)
            }
        }
        crate::editor::substitute::Plan::Substitute { .. } => (
            crate::editor::afm::winansi_encode(&request.replacement)
                .ok_or(AppError::GlyphsNotCoverable)?,
            None,
        ),
        // MECH-B: the bytes are the subset's chosen codes, not characters and not WinAnsi.
        // `subset` already refused a character it could not map, so a `None` here would be a
        // mismatch between two functions in the same commit, not a user-facing case.
        crate::editor::substitute::Plan::Embed { subset, .. } => (
            subset.encode(&request.replacement).ok_or_else(|| {
                AppError::SubsetBuildFailed(
                    "the subset carries no code for a character it was built from".into(),
                )
            })?,
            None,
        ),
        // P2.7.7: two-byte CIDs, not one-byte codes. The bytes are the CIDs the written
        // program draws, so they and the font installed below cannot disagree.
        crate::editor::substitute::Plan::EmbedCid { subset, .. } => (
            subset.encode(&request.replacement).ok_or_else(|| {
                AppError::CidSubsetBuildFailed(
                    "the CID subset carries no CID for a character it was built from".into(),
                )
            })?,
            None,
        ),
    };

    // T13: the width gate compares the FINAL font's metrics. When MECH-A fires, the final
    // font is the standard-14 substitute and its AFM widths are authoritative; when MECH-B
    // fires it is the subset's own `hmtx`; otherwise the caller's PDFium measurement is.
    // `old_width` is unchanged either way (O1).
    let (new_width, substitution, note) = match &plan {
        crate::editor::substitute::Plan::KeepOriginal => {
            // P2.7.5: a CID run's advance comes from its own `/W` then `/DW`, which is what the
            // renderer uses — PDFium's box width is the union of a merged selection and is not
            // comparable to one replacement string.
            let width = match &cid {
                Some(cid) => cid
                    .advance(&new_bytes, request.font_size)
                    .ok_or(AppError::GlyphsNotCoverable)?,
                None => (request.measure)(&request.replacement)?,
            };
            (width, None, None)
        }
        crate::editor::substitute::Plan::Substitute { base_font, note } => {
            let width = crate::editor::substitute::substitute_width(
                base_font,
                &request.replacement,
                request.font_size,
            )
            .ok_or(AppError::GlyphsNotCoverable)?;
            (width, Some(base_font.clone()), Some(note.clone()))
        }
        // T13: the width gate compares the FINAL font's metrics, and here that is the subset's
        // own `hmtx`. Reading the source face instead would be the same numbers today and a
        // different claim the moment a subset adjusts an advance.
        // Same rule for the CID subset: the final font's own `hmtx`, which is also what the
        // `/W` written beside it states, so the gate and the file agree by construction.
        crate::editor::substitute::Plan::EmbedCid { subset, note, .. } => {
            let width = subset
                .advance(&request.replacement, request.font_size)
                .ok_or_else(|| {
                    AppError::CidSubsetBuildFailed(
                        "the CID subset could not measure the replacement it was built for".into(),
                    )
                })?;
            (width, Some(subset.base_font.clone()), Some(note.clone()))
        }
        crate::editor::substitute::Plan::Embed { subset, note, .. } => {
            let width = subset
                .advance(&request.replacement, request.font_size)
                .ok_or_else(|| {
                    AppError::SubsetBuildFailed(
                        "the subset could not measure the replacement it was built for".into(),
                    )
                })?;
            // The written `/BaseFont`, so the disclosure names the face the run now uses. The
            // writer dispatches on `FaceWrite`, not on this field being `Some`, so carrying the
            // name here no longer means "install `/FS1`".
            (width, Some(subset.base_font.clone()), Some(note.clone()))
        }
    };
    // P2.7.4: `new_width` above is a **text-space** length (font metrics at `font_size`), and
    // `request.old_width` is the run's quota in **page space**. Under a non-identity CTM they
    // differ by exactly the run's scale factor, so comparing them unchanged would refuse every
    // scaled run with two numbers that look like a measurement disagreement. Converting the
    // replacement through the same matrix is the honest comparison. No uniform scale means no
    // honest comparison at all, so the run refuses rather than pick a factor.
    let scaled_new_width = match run.page_scale {
        Some(scale) => new_width * scale,
        None => {
            return Err(refuse(Gate::FitsWidth));
        }
    };
    // P3.13.1: a chosen fit is only applied when the replacement overflows *and* the run has
    // the shape the fit writer can scale (one showing operation, no range). A choice that is
    // below the readable floor, or a shape it cannot write, falls through to the refusal —
    // honestly, with the same alternatives named.
    let mut fit_write: Option<textlocate::FitWrite> = None;
    if !fits_within(request.old_width, scaled_new_width) {
        // P2.8 R-6 (A10): "wider than the run's own advance" is not the same question as "wider
        // than the line has room for". When the run is one fragment of a `TJ` array with a tail
        // and the line still fits inside the content box, the replacement is a **reflow** — the
        // rest of the line moves and nothing else does — not a refusal.
        //
        // Only the paths that leave the run's own glyphs in its own font can reflow here. A
        // substitution or an embedded subset writes bytes the reflow's measurement did not
        // produce, and the font-swap legs below are the machinery for that; mixing the two would
        // record one write twice. A merged or ranged selection is likewise a different write.
        let reflowable = request.fragments.is_empty()
            && request.range.is_empty()
            && matches!(plan, crate::editor::substitute::Plan::KeepOriginal)
            && cid.is_none();
        if reflowable {
            if let Some(outcome) = try_reflow(document, request, &runs, run)? {
                return Ok(outcome);
            }
        }
        if fit == Some(TextFit::Extend) {
            // P3.13.4: a merged run extends too when it keeps its own font and is not a range;
            // the merged write moves the replacement into the head fragment and clears the tail.
            let merged_extendable = !request.fragments.is_empty()
                && request.range.is_empty()
                && matches!(plan, crate::editor::substitute::Plan::KeepOriginal)
                && cid.is_none();
            if !reflowable && !merged_extendable {
                return Err(AppError::TextRunNotEditable(format!(
                    "this replacement cannot extend onto the following line because it is \
                     written through a substituted font or a range selection; select a narrower \
                     range, or use the annotation tools to add a note (gate: {})",
                    Gate::FitsWidth.name()
                )));
            }
            if reflowable {
                if let Some(outcome) = try_extend(document, request, &runs, run)? {
                    return Ok(outcome);
                }
            } else if let Some(outcome) =
                try_extend_merged(document, request, &runs, run, &all_runs)?
            {
                return Ok(outcome);
            }
        }
        if let Some(choice) = fit {
            fit_write = fit_write_for(choice, request, run, scaled_new_width, &runs)?;
        }
        if fit_write.is_none() {
            return Err(FitsWidthRefusal {
                old_width: request.old_width,
                new_width: scaled_new_width,
                font_size: run.font_size,
                following_line: following_line_exists(&runs, run),
            }
            .into_error());
        }
    }

    // Bytes first, then the `/Fx` swap, so a failure in either leaves no half-done state
    // visible. A merged run (P2.4.1 T18) does both in ONE decode -> mutate -> encode pass: the
    // head fragment carries the whole replacement, the rest are cleared to empty, and the swap
    // rides along so bytes and typeface change together or not at all. An ordinary run is the
    // one-fragment case of the same call.
    let mut writes = vec![textlocate::FragmentWrite {
        id: request.run_id.clone(),
        expected: request.expected.clone(),
        new_bytes: new_bytes.clone(),
    }];
    for fragment in &request.fragments {
        writes.push(textlocate::FragmentWrite {
            id: fragment.run_id.clone(),
            expected: fragment.text.clone(),
            // Empty: the run is shown once, not once per fragment. The `TJ` numbers between the
            // operands are left in place (T19).
            new_bytes: Vec::new(),
        });
    }
    for fragment in range_writes {
        writes.push(fragment);
    }
    let embedded = match &plan {
        crate::editor::substitute::Plan::Embed { subset, .. } => Some(subset),
        _ => None,
    };
    let embedded_cid = match &plan {
        crate::editor::substitute::Plan::EmbedCid { subset, .. } => Some(subset),
        _ => None,
    };
    let merged = textlocate::MergedWrite {
        fragments: writes,
        substitute: substitution.as_deref(),
        embed: embedded,
        embed_cid: embedded_cid,
        face: if embedded_cid.is_some() {
            textlocate::FaceWrite::EmbedCid
        } else if embedded.is_some() {
            textlocate::FaceWrite::Embed
        } else if substitution.is_some() {
            textlocate::FaceWrite::Substitute
        } else {
            textlocate::FaceWrite::Keep
        },
        replacement: Some(&request.replacement),
        level: level.clone(),
        fit: fit_write,
    };
    let (mut inverse, actual_text_preserved) =
        textlocate::apply_merged(document, request.page, page_id, &merged)?;
    let mut clones = clones;
    for clone in &mut clones {
        // The private `/Resources` is created lazily by the write path, and only when the edit
        // needed it (Q3). Comparing the clone against the form it came from records exactly
        // what was made; predicting it here would record a copy that never happened.
        let sibling = textlocate::XObjectStep {
            name: clone.old_name.clone(),
            op_index: clone.do_index,
        };
        let copied = textlocate::XObjectStep {
            name: clone.new_name.clone(),
            op_index: clone.do_index,
        };
        let before = textlocate::form_resources_id(
            document,
            page_id,
            &[clone.parent_path.clone(), vec![sibling]].concat(),
        );
        let after = textlocate::form_resources_id(
            document,
            page_id,
            &[clone.parent_path.clone(), vec![copied]].concat(),
        );
        if after.is_some() && after != before {
            clone.cloned_resources = after;
        }
    }
    inverse.xobject_clones = clones;

    Ok(EditOutcome {
        inverse,
        substitution,
        note,
        actual_text_preserved,
    })
}

/// Turns a selected **range of runs** into the tail writes that clear it, or refuses
/// `selection-range` (P2.6 T26).
///
/// The range is one span when it is consecutive in the content stream, one style at one
/// size, on one baseline, and running rightward. Those are the same conditions [`mergeable`]
/// asks of two fragments, applied to whole runs; a range that fails any of them is a
/// multi-line or mixed-typeface selection, and replacing it with one run's text would silently
/// delete text the user meant to keep.
///
/// A range run's own fragments are already in `request.fragments` when it is a merged run, so
/// clearing the range run's head here is enough: its tail fragments were cleared with the
/// head's merged tail.
fn validate_run_range(
    all_runs: &[textlocate::RawRun],
    head: &textlocate::RawRun,
    request: &EditRequest<'_>,
) -> Result<Vec<textlocate::FragmentWrite>, AppError> {
    if request.range.is_empty() {
        return Ok(Vec::new());
    }
    let mut previous = head;
    let mut writes = Vec::with_capacity(request.range.len());
    for reference in &request.range {
        let next = all_runs
            .iter()
            .find(|run| run.id == reference.run_id)
            .ok_or(AppError::TextRunMismatch)?;
        if next.text != reference.text {
            return Err(AppError::TextRunMismatch);
        }
        // P2.7.3 X1: "consecutive" means consecutive *in one stream*. Two runs in different
        // forms are not one span however their indices read, and one write could not clear
        // both.
        let same_stream = next.id.xobject_path == previous.id.xobject_path;
        let consecutive = if next.id.op_index == previous.id.op_index {
            next.id.operand_path > previous.id.operand_path
        } else {
            next.id.op_index > previous.id.op_index
        };
        let same_style = next.style_class == previous.style_class
            && sizes_match(next.font_size, previous.font_size);
        let same_baseline = (next.baseline() - previous.baseline()).abs() <= BASELINE_TOLERANCE;
        let rightward = next.origin.0 >= previous.origin.0;
        if !(same_stream && consecutive && same_style && same_baseline && rightward) {
            return Err(refuse(Gate::SelectionRange));
        }
        writes.push(textlocate::FragmentWrite {
            id: next.id.clone(),
            expected: next.text.clone(),
            new_bytes: Vec::new(),
        });
        previous = next;
    }
    Ok(writes)
}

/// Reverses a text edit from its recorded inverse (T5), re-validating first.
///
/// `document` must currently be in the post-edit state; the inverse's `page` and address
/// identify the run, and `new_bytes` is what should be there now.
///
/// A merged edit (P2.4.1 T18) recorded its remaining fragments in `also` and any further `Tf`
/// swaps in `font_swap.also`; all of them are restored here, so one merged edit is one undo. A
/// stale inverse — one whose recorded bytes are not what the document now holds — refuses
/// rather than replaying an edit the user did not make.
///
/// A form edit (P2.7.3 Q6) restores its operand bytes in the **clone's** stream, repoints every
/// `Do` it changed back at the original name, and drops the clones — one pass, one undo entry.
pub fn revert(document: &mut Document, operation: &ContentOperation) -> Result<(), AppError> {
    let page_id = page_id(document, operation.page)?;
    let level = &operation.xobject_path;
    let mut content = textlocate::read_level(document, page_id, level)?;

    // Every write the edit made, head first.
    let writes: Vec<&ContentOperation> = std::iter::once(operation)
        .chain(operation.also.iter())
        .collect();

    // Q6, leg one: each `Do` must still name the clone this edit installed. Checking before
    // any mutation means a `Do` someone else has since repointed refuses the whole undo rather
    // than half reverting it and repointing a draw the user never edited.
    for clone in &operation.xobject_clones {
        let enclosing = textlocate::read_level(document, page_id, &clone.parent_path)?;
        let operation_at_do = enclosing
            .operations
            .get(clone.do_index)
            .ok_or(AppError::TextRunMismatch)?;
        if operation_at_do.operator != "Do"
            || operation_at_do
                .operands
                .first()
                .and_then(|o| o.as_name().ok())
                != Some(clone.new_name.as_slice())
        {
            return Err(AppError::TextRunMismatch);
        }
    }

    for write in &writes {
        // Ruling A (2026-11-02): a vector leg is checked as an operator-vector replacement, not
        // as an operand's bytes. It has no operand path to read — the reflow changed the
        // operation count, so `op_index` plus the recorded length is the whole address.
        //
        // The check is the same discipline the byte legs use: if the operations there are not
        // what this edit left, something else has written since, and replaying the inverse would
        // undo an edit the user did not make.
        if let Some(ops) = &write.ops {
            if encode_ops(vector_at(&content, write.op_index, ops.new_ops_len()?)) != ops.new_stream
            {
                return Err(AppError::TextRunMismatch);
            }
            continue;
        }
        let current = content
            .operations
            .get(write.op_index)
            .and_then(|op| string_at(op, &write.operand_path))
            .ok_or(AppError::TextRunMismatch)?;
        if current != write.new_bytes.as_slice() {
            // Something else changed these bytes since; replaying the inverse would undo an
            // edit the user did not make.
            return Err(AppError::TextRunMismatch);
        }
    }

    {
        for write in &writes {
            // Ruling A: a vector leg is replayed by restoring the operations it replaced. The
            // splice goes in where the write went, and its length is the recorded one, so the
            // operator count returns to what it was — this is the half that makes a reflow one
            // undo rather than a partial restore.
            if let Some(ops) = &write.ops {
                let restored = lopdf::content::Content::decode(&ops.old_stream)
                    .map_err(|_| AppError::TextRunMismatch)?
                    .operations;
                let end = write.op_index + ops.new_ops_len()?;
                if end > content.operations.len() {
                    return Err(AppError::TextRunMismatch);
                }
                content.operations.splice(write.op_index..end, restored);
                continue;
            }
            let slot = string_at_mut(
                content
                    .operations
                    .get_mut(write.op_index)
                    .ok_or(AppError::TextRunMismatch)?,
                &write.operand_path,
            )
            .ok_or(AppError::TextRunMismatch)?;
            *slot = write.old_bytes.clone();
        }

        // Undo the font swaps alongside the bytes (Stage 2 T10/T16): leaving a substitute in
        // place while restoring the text would silently keep the changed typeface.
        if let Some(swap) = &operation.font_swap {
            for swap in std::iter::once(swap).chain(swap.also.iter()) {
                let slot = operation_at_mut(&mut content, swap).ok_or(AppError::TextRunMismatch)?;
                *slot = swap.old_name.clone();
            }
        }

        // Undo a `/Properties` clone (P2.7.1 B-7): the `BDC` goes back to the name it used
        // before the edit. A `BDC` that no longer names the clone means something else edited
        // it since, and repointing it would undo an edit the user did not make.
        if let Some(clone) = &operation.property_clone {
            let bdc = content
                .operations
                .get_mut(clone.op_index)
                .ok_or(AppError::TextRunMismatch)?;
            if bdc.operator != "BDC"
                || bdc.operands.get(1).and_then(|name| name.as_name().ok())
                    != Some(clone.new_name.as_slice())
            {
                return Err(AppError::TextRunMismatch);
            }
            *bdc.operands.get_mut(1).ok_or(AppError::TextRunMismatch)? =
                lopdf::Object::Name(clone.old_name.clone());
        }
    }

    textlocate::write_level(document, page_id, level, &content)?;
    textlocate::prune_unused_embedded_fonts(document, page_id, level, &content.operations);

    // The `/Properties` clone is now unreferenced; drop it so an undo leaves the file as it was
    // rather than accumulating one orphan per edit-then-undo cycle.
    if let Some(clone) = &operation.property_clone {
        if let Some(properties) = textlocate::properties_mut(document, page_id) {
            let is_our_clone = properties
                .get(&clone.new_name)
                .ok()
                .and_then(|entry| entry.as_reference().ok())
                == Some(clone.clone_object);
            if is_our_clone {
                properties.remove(&clone.new_name);
                document.objects.remove(&clone.clone_object);
            }
        }
    }

    // Q6, leg two: put each `Do` back, then drop what the edit created, so edit-then-undo
    // leaves the file as it was rather than one orphan per cycle.
    for clone in &operation.xobject_clones {
        let mut enclosing = textlocate::read_level(document, page_id, &clone.parent_path)?;
        let operation_at_do = enclosing
            .operations
            .get_mut(clone.do_index)
            .ok_or(AppError::TextRunMismatch)?;
        *operation_at_do
            .operands
            .first_mut()
            .ok_or(AppError::TextRunMismatch)? = lopdf::Object::Name(clone.old_name.clone());
        textlocate::write_level(document, page_id, &clone.parent_path, &enclosing)?;

        textlocate::remove_xobject_name(
            document,
            page_id,
            &clone.parent_path,
            &clone.new_name,
            clone.clone_object,
        );
        // The clone object before its resources: while the clone exists it still points at the
        // private dictionary, so removing the dictionary first would leave it looking in use.
        if !textlocate::object_is_referenced(document, clone.clone_object) {
            document.objects.remove(&clone.clone_object);
        }
        if let Some(cloned) = clone.cloned_resources {
            if !textlocate::object_is_referenced(document, cloned) {
                document.objects.remove(&cloned);
            }
        }
    }

    Ok(())
}

/// The mutable resource-name operand a [`FontSwap`] names.
fn operation_at_mut<'a>(
    content: &'a mut lopdf::content::Content<Vec<lopdf::content::Operation>>,
    swap: &crate::editor::textlocate::FontSwap,
) -> Option<&'a mut Vec<u8>> {
    let path = swap.operand_path.as_slice();
    let operation = content.operations.get_mut(swap.op_index)?;
    let mut current = operation.operands.get_mut(*path.first()?)?;
    for index in &path[1..] {
        current = current.as_array_mut().ok()?.get_mut(*index)?;
    }
    match current {
        lopdf::Object::Name(name) => Some(name),
        _ => None,
    }
}

// Local copies of the string accessors, so `revert` does not depend on `textlocate`'s
// private helpers staying public. They are three lines each and identical.
/// The `len` operations starting at `op_index`, encoded with the same encoder `write_level`
/// writes.
///
/// Fewer operations than asked for yields a shorter encoding, which never equals the recorded
/// one — that is the whole check, so a truncated stream refuses rather than matching a prefix.
fn vector_at(
    content: &lopdf::content::Content<Vec<lopdf::content::Operation>>,
    op_index: usize,
    len: usize,
) -> Vec<lopdf::content::Operation> {
    content
        .operations
        .iter()
        .skip(op_index)
        .take(len)
        .cloned()
        .collect()
}

/// `Content::encode` over a bare operation vector, which is what both `write_level` and the
/// recorded inverse use. The two must be the same encoder or the comparison is between two
/// descriptions of the same stream (the reason `reflow::encode` exists).
fn encode_ops(operations: Vec<lopdf::content::Operation>) -> Vec<u8> {
    crate::editor::reflow::encode(&operations)
}

fn string_at<'a>(operation: &'a lopdf::content::Operation, path: &[usize]) -> Option<&'a [u8]> {
    let mut current = operation.operands.get(*path.first()?)?;
    for index in &path[1..] {
        current = current.as_array().ok()?.get(*index)?;
    }
    match current {
        lopdf::Object::String(bytes, _) => Some(bytes),
        _ => None,
    }
}

fn string_at_mut<'a>(
    operation: &'a mut lopdf::content::Operation,
    path: &[usize],
) -> Option<&'a mut Vec<u8>> {
    let mut current = operation.operands.get_mut(*path.first()?)?;
    for index in &path[1..] {
        current = current.as_array_mut().ok()?.get_mut(*index)?;
    }
    match current {
        lopdf::Object::String(bytes, _) => Some(bytes),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::testpdf;

    fn measure_fixed(width: f32) -> impl Fn(&str) -> Result<f32, AppError> {
        move |_| Ok(width)
    }

    fn request<'a>(
        run: &RawRun,
        replacement: &str,
        old_width: f32,
        measure: WidthMeasure<'a>,
    ) -> EditRequest<'a> {
        EditRequest {
            page: 0,
            run_id: run.id.clone(),
            expected: run.text.clone(),
            replacement: replacement.to_string(),
            old_width,
            font_size: 24.0,
            allow_substitution: true,
            fragments: Vec::new(),
            range: Vec::new(),
            measure,
        }
    }

    /// A test run at a given origin, size and font, for the merge predicates.
    fn test_run(text: &str, x: f32, size: f32, font: &str) -> RawRun {
        let approximation = text.chars().count() as f32 * 0.5 * size;
        RawRun {
            id: RunId {
                op_index: 0,
                operand_path: vec![0],
                xobject_path: Vec::new(),
            },
            bytes: text.as_bytes().to_vec(),
            text: text.to_string(),
            font_key: font.as_bytes().to_vec(),
            operator: "Tj".to_string(),
            origin: (x, 700.0),
            // Identity transform: page space and text space coincide, which is what these
            // merge predicates have always assumed.
            page_origin: (x, 700.0),
            page_scale: Some(1.0),
            frame: RunFrame::PAGE,
            font_size: size,
            advance: approximation,
            // The approximation doubles as the exact metric here, so a unit test that does not
            // care about the metric source behaves as before (P2.4.2 Phase A).
            advance_exact: Some(approximation),
            composable: true,
            // Tests name the font by its style class; the face is the same name, so a test
            // that wants "same style, different face" sets `face` directly.
            face: font.to_string(),
            style_class: font.to_string(),
            marked_content: Vec::new(),
            rise: 0.0,
            horizontal_scale: 1.0,
            xobject_refusal: None,
        }
    }

    #[test]
    fn merges_fragments_on_one_baseline_within_a_quarter_em() {
        // "He" then "llo", the second starting exactly where the first ends.
        let head = test_run("He", 72.0, 12.0, "F1");
        let next = test_run("llo", 72.0 + head.advance, 12.0, "F1");
        assert!(mergeable(&head, &next, false, None, None));
    }

    /// P2.7.4 Q7: fragments at different angles are not one line even when they abut. A merged
    /// write puts the whole replacement in the head fragment and draws it through the head's
    /// matrix, so a tail drawn at another angle would be re-laid along the head's axis.
    ///
    /// Everything the older gates look at is deliberately identical here: same face, same
    /// size, contiguous, no space. Only the direction differs, so the test fails if the
    /// direction check is removed rather than passing for some other reason.
    #[test]
    fn does_not_merge_fragments_drawn_at_different_angles() {
        let head = test_run("He", 72.0, 12.0, "F1");
        let mut next = test_run("llo", 72.0 + head.advance, 12.0, "F1");
        next.frame = RunFrame::from_vectors((0.0, 1.0), (-1.0, 0.0));

        assert!(
            !mergeable(&head, &next, false, None, None),
            "a 90 degree tail must not join a horizontal head"
        );
        // The control: the same pair with matching frames does merge.
        let upright = test_run("llo", 72.0 + head.advance, 12.0, "F1");
        assert!(mergeable(&head, &upright, false, None, None));
    }

    /// A turned pair *does* merge with itself: the direction gate must separate angles, not
    /// reject every non-horizontal run.
    #[test]
    fn merges_fragments_that_share_a_turned_direction() {
        let turned = RunFrame::from_vectors((0.0, 1.0), (-1.0, 0.0));
        let mut head = test_run("He", 72.0, 12.0, "F1");
        head.frame = turned;
        let mut next = test_run("llo", 72.0 + head.advance, 12.0, "F1");
        next.frame = turned;

        assert!(mergeable(&head, &next, false, None, None));
    }

    /// P2.7.1 B-5: `Ts` is a merge boundary. A raised operand sits on a different ink baseline
    /// than the text it follows, so merging them would write the superscript into the body run.
    #[test]
    fn does_not_merge_across_a_rise_change() {
        let head = test_run("E", 72.0, 12.0, "F1");
        let mut next = test_run("2", 72.0 + head.advance, 12.0, "F1");
        // Same pen baseline, different ink: exactly what `Ts 5` produces.
        next.rise = 5.0;
        assert_eq!(
            next.origin.1, head.origin.1,
            "the fixture must share a pen baseline"
        );
        assert!(!mergeable(&head, &next, false, None, None));
    }

    /// The control: adding the same rise to *both* operands keeps them on one baseline, so the
    /// gate above cannot be passing merely because `rise` is non-zero.
    #[test]
    fn merges_two_runs_raised_by_the_same_ts() {
        let mut head = test_run("He", 72.0, 12.0, "F1");
        head.rise = 5.0;
        let mut next = test_run("llo", 72.0 + head.advance, 12.0, "F1");
        next.rise = 5.0;
        assert!(mergeable(&head, &next, false, None, None));
    }

    /// P2.6 T26: two *resources* that name the same face are one style, so a producer's
    /// mid-word resource switch does not split the line. The Maastricht brochure does exactly
    /// this (`F4`/`F5`, both Times at 14.064pt).
    ///
    /// P2.7.5: this survives only because both are *composable* — a simple font can draw an
    /// arbitrary replacement, so either resource can carry the merged write.
    #[test]
    fn merges_across_resources_that_name_the_same_face() {
        let head = test_run("Scien", 72.0, 12.0, "Times-Roman");
        let next = test_run("tific", 72.0 + head.advance, 12.0, "Times-Roman");
        let mut other_resource = next.clone();
        other_resource.font_key = b"F9".to_vec();
        assert!(mergeable(&head, &other_resource, false, None, None));
    }

    /// P2.7.5 §1.1(a): same style class, different face. `ArialMT` and `ABCDEE+Monaco` are both
    /// `Helvetica` to `style_match`, but a merged write through either would delete the other's
    /// glyphs. They must stay two runs.
    #[test]
    fn never_merges_two_faces_that_share_a_style_class() {
        let head = test_run("Each hour", 72.0, 12.0, "Helvetica");
        let mut next = test_run(" of lecture", 72.0 + head.advance, 12.0, "Helvetica");
        next.face = "Monaco".to_string();
        assert_eq!(head.style_class, next.style_class);
        assert!(!mergeable(&head, &next, false, None, None));
    }

    /// P2.7.5: a fragment whose font cannot draw the replacement is not a merge target, even
    /// when its style class matches. The Maastricht line's Monaco is split across `F3`
    /// (`TrueType`, editable) and `F6` (`Type0/Identity-H`, CID codes); a merged write through
    /// `F3`'s encoding would emit the second fragment's Unicode as unrelated glyphs.
    #[test]
    fn never_merges_a_fragment_whose_font_cannot_be_rewritten() {
        let head = test_run("Each hour", 72.0, 12.0, "Monaco");
        let mut next = test_run(" of lecture", 72.0 + head.advance, 12.0, "Monaco");
        next.composable = false;
        assert!(!mergeable(&head, &next, false, None, None));
    }

    /// A real style change still splits: bold is not roman, and a serif is not a sans.
    #[test]
    fn never_merges_across_a_style_change() {
        let head = test_run("Scien", 72.0, 12.0, "Times-Roman");
        let bold = test_run("tific", 72.0 + head.advance, 12.0, "Times-Bold");
        assert!(!mergeable(&head, &bold, false, None, None));
        let sans = test_run("tific", 72.0 + head.advance, 12.0, "Helvetica");
        assert!(!mergeable(&head, &sans, false, None, None));
    }

    #[test]
    fn never_merges_across_a_font_or_a_size() {
        let head = test_run("AB", 72.0, 12.0, "F1");
        // Same position and size, different font: the merged run could not be encoded with
        // one font (T19).
        let other_font = test_run("CD", 72.0 + head.advance, 12.0, "F2");
        assert!(!mergeable(&head, &other_font, false, None, None));
        // Same font and position, different size: a heading is not a body word.
        let other_size = test_run("CD", 72.0 + head.advance, 10.0, "F1");
        assert!(!mergeable(&head, &other_size, false, None, None));
    }

    #[test]
    fn never_merges_across_a_line_break() {
        let head = test_run("AB", 72.0, 12.0, "F1");
        let mut next = test_run("CD", 72.0 + head.advance, 12.0, "F1");
        next.origin.1 = head.origin.1 + 12.0; // next line
        assert!(!mergeable(&head, &next, false, None, None));
    }

    #[test]
    fn merges_body_words_but_not_heading_words_at_the_same_absolute_gap() {
        // The whole reason the threshold is relative: a 3pt gap is inside a 24pt heading's
        // letter-spacing but a whole extra word at 9pt. An absolute constant would get one of
        // these wrong whichever value it picked.
        let body_head = test_run("foo", 72.0, 9.0, "F1");
        let body_next = test_run("bar", 72.0 + body_head.advance + 3.0, 9.0, "F1");
        // 3pt gap vs tolerance 0.25*9 = 2.25pt: too far, the words stay separate.
        assert!(!mergeable(&body_head, &body_next, false, None, None));

        let head_head = test_run("Fo", 72.0, 24.0, "F1");
        let head_next = test_run("o", 72.0 + head_head.advance + 3.0, 24.0, "F1");
        // 3pt gap vs tolerance 0.25*24 = 6pt: fine, the heading's glyphs merge.
        assert!(mergeable(&head_head, &head_next, false, None, None));
    }

    /// P2.4.2 O-Chain-2: the widened `0.5em` gap applies **only** when PDFium's reconstructed
    /// text carries a real space at the seam; without the space flag it never does.
    #[test]
    fn the_widened_gap_needs_a_real_space_at_the_seam() {
        // A 4pt gap at 12pt: 0.33em, past the 0.25em bound but inside the 0.5em one.
        let head = test_run("foo", 72.0, 12.0, "F1");
        let next = test_run("bar", 72.0 + head.advance + 4.0, 12.0, "F1");
        assert!(
            !mergeable(&head, &next, false, None, None),
            "no space at the seam, so the quarter-em bound still applies"
        );
        assert!(
            mergeable(&head, &next, true, None, None),
            "PDFium shows a space there, so the seam is one word-space apart"
        );
    }

    /// P2.4.2: a relative size rule, not a flat tenth of a point. A large face rounded to a
    /// different hundredth between two operands is still one run.
    #[test]
    fn size_equality_is_relative_not_a_flat_tenth_of_a_point() {
        assert!(sizes_match(48.0, 48.05), "1% of 48pt tolerates 0.05pt");
        assert!(
            !sizes_match(9.0, 9.3),
            "but 0.3pt at 9pt is a different size"
        );
        // The floor: below the 1% band the flat 0.2pt applies.
        assert!(sizes_match(8.0, 8.15));
        assert!(!sizes_match(8.0, 8.3));
    }

    /// P2.4.2 overlap guard: a negative gap past `-0.05em` is a mis-measure, not a seam, and
    /// must break the chain rather than weld two colliding fragments together.
    #[test]
    fn a_large_overlap_breaks_the_chain() {
        let head = test_run("AB", 72.0, 12.0, "F1");
        // Inside the 0.05em (0.6pt) overlap: still one chain.
        let touching = test_run("CD", 72.0 + head.advance - 0.3, 12.0, "F1");
        assert!(mergeable(&head, &touching, false, None, None));
        // Past it: the head's advance overshot, so do not join.
        let overlapping = test_run("CD", 72.0 + head.advance - 2.0, 12.0, "F1");
        assert!(!mergeable(&head, &overlapping, false, None, None));
    }

    /// The T-1 acceptance from the plan: a run with `Ts 5` must pair to the box that is
    /// 5pt above its pen.
    ///
    /// The fixture is built so the two readings disagree: the body box ends exactly at the
    /// pen (`695..700`), the raised box starts exactly at the ink (`705..712`). Measuring the
    /// pen therefore pairs downward, and measuring the ink pairs upward — the boxes cannot
    /// both match, which is what makes this test able to fail.
    #[test]
    fn a_raised_run_pairs_to_the_box_offset_by_its_rise() {
        use crate::editor::runmetrics::PdfiumRun;
        let grid = crate::editor::runmetrics::PdfiumCharGrid {
            text: "HIGH".to_string(),
            chars: Vec::new(),
        };

        let mut run = test_run("HIGH", 72.0, 12.0, "F1");
        run.rise = 5.0;
        run.origin.1 = 700.0; // pen at 700, ink at 705

        let body = PdfiumRun {
            text: "BASE".to_string(),
            font_name: "Helvetica".to_string(),
            font_size: 12.0,
            x0: 72.0,
            x1: 92.0,
            y0: 688.0,
            y1: 700.0,
            width: 20.0,
        };
        let raised = PdfiumRun {
            y0: 705.0,
            y1: 717.0,
            ..body.clone()
        };
        let rects = vec![body, raised];
        // Rendered baselines: the body sits on 700, the raised glyphs on 705.
        let pair = pair_run(&run, &rects, &[700.0, 705.0], &grid).expect("pairs");
        assert_eq!(
            pair.rect, 1,
            "the run's ink sits at 705, so it belongs to the raised box, not the body"
        );
        assert_eq!(pair.confidence, PairConfidence::Strong);
    }

    #[test]
    fn text_equality_only_breaks_a_geometric_tie() {
        use crate::editor::runmetrics::PdfiumRun;
        let box_at = |text: &str, x0: f32| PdfiumRun {
            text: text.to_string(),
            font_name: "Helvetica".to_string(),
            font_size: 12.0,
            x0,
            y0: 700.0,
            x1: x0 + 20.0,
            y1: 712.0,
            width: 20.0,
        };
        // Two boxes that are geometrically indistinguishable at the run's origin: the same
        // baseline, the same left edge, the same delta. Only exact text can separate them, and
        // §3 step 2 says it does — but it is the *last* key, so geometry still wins whenever it
        // can (the next case).
        let run = test_run("He", 72.0, 12.0, "F1");
        let rects = vec![box_at("other", 72.0), box_at("He", 72.0)];
        let grid = crate::editor::runmetrics::PdfiumCharGrid {
            text: String::new(),
            chars: Vec::new(),
        };
        let pair = pair_run(&run, &rects, &box_baselines(&rects, &grid), &grid)
            .expect("a containing box pairs");
        assert_eq!(pair.rect, 1, "exact text breaks the tie");

        // Geometry first: a box whose baseline is nearer wins even though its text differs,
        // because text must never override the position T17 pairs on.
        let mut exact_but_far = box_at("He", 72.0);
        exact_but_far.y0 = 700.2;
        exact_but_far.y1 = 712.2;
        let rects = vec![exact_but_far, box_at("other", 72.0)];
        let pair = pair_run(&run, &rects, &box_baselines(&rects, &grid), &grid)
            .expect("a containing box pairs");
        assert_eq!(
            pair.rect, 1,
            "the nearer baseline wins even though its text differs"
        );
    }

    /// Builds one grid character at `x` with the given advance width, on `baseline` (P2.4.4).
    fn grid_char(
        ch: char,
        x: f32,
        width: f32,
        baseline: f32,
        generated: bool,
    ) -> crate::editor::runmetrics::PdfiumChar {
        crate::editor::runmetrics::PdfiumChar {
            unicode: Some(ch),
            generated,
            x0: x,
            y0: baseline - 3.0,
            x1: x + width,
            y1: baseline + 9.0,
            ink_x0: x,
            ink_y0: baseline,
            ink_x1: x + width,
            ink_y1: baseline + 9.0,
            origin_x: x,
            origin_y: baseline,
            font_size: 12.0,
        }
    }

    /// A PDFium box for the pairing tests, at the module level so a T24 test can use it too.
    fn test_box(text: &str, x0: f32) -> crate::editor::runmetrics::PdfiumRun {
        crate::editor::runmetrics::PdfiumRun {
            text: text.to_string(),
            font_name: "Helvetica".to_string(),
            font_size: 12.0,
            x0,
            y0: 700.0,
            x1: x0 + 20.0,
            y1: 712.0,
            width: 20.0,
        }
    }

    /// A box whose bottom edge sits below its baseline by a descender depth — the Maastricht
    /// shape, where `versity`'s `y` pushes `y0` 3.39pt under the pen origin.
    #[test]
    fn rendered_baseline_reads_the_grid_pen_not_the_box_bottom() {
        let grid = crate::editor::runmetrics::PdfiumCharGrid {
            text: "y".to_string(),
            chars: vec![grid_char('y', 72.0, 7.2, 700.0, false)],
        };
        let mut rect = test_box("y", 72.0);
        // The box bottom is 3.4pt below the baseline (a descender), so `rect.y0` alone would
        // *never* equal the run's origin and every pair would be weak.
        rect.y0 = 696.6;
        rect.y1 = 712.0;
        rect.x1 = 79.2;
        assert_eq!(
            rendered_baseline(&rect, &grid, RunFrame::PAGE),
            700.0,
            "the baseline comes from the characters, not the descender-depth bottom edge"
        );

        // With no grid in the box's window the bottom edge still stands in, so an in-memory
        // test with an empty grid is unchanged.
        let empty = crate::editor::runmetrics::PdfiumCharGrid {
            text: String::new(),
            chars: Vec::new(),
        };
        assert_eq!(rendered_baseline(&rect, &empty, RunFrame::PAGE), 696.6);
    }

    /// A descender line's pair is strong **only** because the baseline is read from the grid.
    #[test]
    fn a_descender_line_pairs_strongly_once_the_baseline_comes_from_the_grid() {
        let grid = crate::editor::runmetrics::PdfiumCharGrid {
            text: "y".to_string(),
            chars: vec![grid_char('y', 72.0, 7.2, 700.0, false)],
        };
        let run = test_run("y", 72.0, 12.0, "F1");
        let mut rect = test_box("y", 72.0);
        rect.y0 = 696.6; // 3.4pt descender depth
        rect.y1 = 712.0;
        rect.x1 = 79.2;
        let rects = vec![rect];
        let pair = pair_run(&run, &rects, &box_baselines(&rects, &grid), &grid)
            .expect("the box contains the origin");
        assert_eq!(
            pair.confidence,
            PairConfidence::Strong,
            "the grid baseline is the run's origin"
        );
    }

    /// T24: fragments inside one object take their spans by **character alignment**, skipping
    /// the generated seam space, and a mis-identified fragment is left on its fallback span.
    #[test]
    fn assign_object_spans_aligns_characters_and_skips_generated_ones() {
        // Grid: "Data| (generated) |Sci" in a 0.6em face at 15pt (9pt a glyph), on the baseline.
        let mut chars = Vec::new();
        let mut x = 46.0_f32;
        for ch in "Data".chars() {
            chars.push(grid_char(ch, x, 9.0_f32, 700.0, false));
            x += 9.0;
        }
        // The kern seam PDFium synthesises: zero width, occupies a slot, no operand owns it.
        chars.push(grid_char(' ', x, 0.0, 700.0, true));
        for ch in "Sci".chars() {
            chars.push(grid_char(ch, x, 9.0_f32, 700.0, false));
            x += 9.0;
        }
        let grid = crate::editor::runmetrics::PdfiumCharGrid {
            text: "Data Sci".to_string(),
            chars,
        };

        let head = test_run("Data", 46.0, 15.0, "F1");
        let tail = test_run("Sci", 85.0, 15.0, "F1");
        let runs = vec![head, tail];
        let mut rect = test_box("Data Sci", 46.0);
        rect.font_size = 15.0;
        rect.x1 = 109.0;
        let rects = vec![rect];
        let pair = Pair {
            rect: 0,
            confidence: PairConfidence::Strong,
            span: None,
            smallest_containing: true,
        };
        let mut pairs = vec![Some(pair), Some(pair)];

        assign_object_spans(&runs, &mut pairs, &rects, &grid);

        let head_span = pairs[0].unwrap().span.expect("head span assigned");
        let tail_span = pairs[1].unwrap().span.expect("tail span assigned");
        assert_eq!(
            (head_span.first, head_span.last),
            (0, 3),
            "Data keeps its own four characters"
        );
        assert_eq!(
            (tail_span.first, tail_span.last),
            (5, 7),
            "Sci starts after the generated seam (index 4), not on it"
        );
        assert_eq!(head_span.x0, 46.0);
        assert_eq!(head_span.x1, 82.0, "Data is 4 x 9pt");
        assert_eq!(tail_span.x0, 82.0, "Sci renders from the seam onward");
        assert_eq!(tail_span.x1, 109.0, "Sci is 3 x 9pt");

        // A fragment whose characters do not match the window keeps its fallback span: give the
        // tail text that is not in the grid and confirm its span is left untouched.
        let stray = test_run("Xyz", 85.0, 15.0, "F1");
        let runs = vec![runs[0].clone(), stray];
        let fallback = CharSpan {
            first: 0,
            last: 0,
            x0: 1.0,
            x1: 2.0,
            y0: 0.0,
            y1: 0.0,
        };
        let mut pairs = vec![
            Some(Pair {
                span: Some(fallback),
                ..pair
            }),
            Some(Pair {
                span: Some(fallback),
                ..pair
            }),
        ];
        assign_object_spans(&runs, &mut pairs, &rects, &grid);
        assert_eq!(
            pairs[1].unwrap().span,
            Some(fallback),
            "a char-identity mismatch falls back, never mis-assigns"
        );
    }

    /// The window's **near-edge** boundary, in the one geometry that separates it from the
    /// far-edge one (P2.7.4).
    ///
    /// A box-bound character belongs to the object while it *starts* before the box's far
    /// edge. Testing its far edge instead drops every glyph that straddles the boundary, and
    /// because PDFium's box stops at the text's advance a run's own last glyph straddles it
    /// whenever the next character follows in the grid. That is why the defect shortened
    /// every line by one glyph.
    ///
    /// The fixture is built so only the near edge can work: the box is 109.0 wide, the
    /// straddling character starts at 108.5 and ends at 117.5. Its *origin* is inside the
    /// box plus tolerance; its *far edge* is not. Measured on the real brochure, 132
    /// window extensions occur across 199 objects, so this is the common case, not a corner.
    #[test]
    fn the_window_admits_a_glyph_that_starts_inside_the_box() {
        let mut chars = Vec::new();
        let mut x = 46.0_f32;
        for ch in "Data".chars() {
            chars.push(grid_char(ch, x, 9.0, 700.0, false));
            x += 9.0;
        }
        // 46 + 36 = 82; these two straddle the box edge at 109.
        chars.push(grid_char('S', 82.0, 9.0, 700.0, false));
        chars.push(grid_char('c', 91.0, 17.5, 700.0, false));
        // Starts inside the box (108.5 < 109), ends outside it (117.5 > 109).
        chars.push(grid_char('i', 108.5, 9.0, 700.0, false));
        let grid = crate::editor::runmetrics::PdfiumCharGrid {
            text: "DataSci".to_string(),
            chars,
        };

        // The object's own text is a **prefix**: the trailing character is claimed by the
        // window's extension, which is the code path the boundary belongs to. A box whose
        // text already matches every grid character never reaches it and tests nothing.
        let mut rect = test_box("DataSc", 46.0);
        rect.font_size = 15.0;
        rect.x1 = 109.0;

        let window = object_window(&rect, &grid, RunFrame::PAGE)
            .expect("the object's text locates in the grid");
        assert_eq!(
            window,
            (0, 6),
            "the character starting at 108.5 is inside a box ending at 109.0; \
             rejecting it is the far-edge bug that dropped the last glyph of every line"
        );
    }

    /// Builds one box per run, sized to that run's **own** measured span (P2.4.2 T22), so a
    /// group test that is not about box-vs-span sees ordinary, non-suspicious boxes. Text is
    /// space-free so the widened O-Chain-2 gap never applies.
    fn group_boxes(
        document: &lopdf::Document,
        runs: &[RawRun],
    ) -> Vec<crate::editor::runmetrics::PdfiumRun> {
        runs.iter()
            .map(|run| {
                let span = measured_span(document, 0, run).unwrap_or(0.0);
                crate::editor::runmetrics::PdfiumRun {
                    text: run.text.clone(),
                    font_name: "Helvetica".to_string(),
                    font_size: run.font_size,
                    x0: run.origin.0,
                    y0: 700.0,
                    x1: run.origin.0 + span,
                    y1: 712.0,
                    width: span,
                }
            })
            .collect()
    }

    #[test]
    fn groups_merge_strongly_paired_consecutive_runs_only() {
        let document = testpdf::simple_winansi();
        let head = test_run("He", 72.0, 12.0, "F1");
        // Placed exactly where the head ends, so the seam is a genuine adjacency, not an
        // overlap (P2.4.2's overlap guard).
        let runs = vec![
            head.clone(),
            test_run("llo", 72.0 + head.advance, 12.0, "F1"),
            test_run("far", 200.0, 12.0, "F1"),
        ];
        let strong = |rect: usize| {
            Some(Pair {
                rect,
                confidence: PairConfidence::Strong,
                span: None,
                smallest_containing: true,
            })
        };
        let boxes = group_boxes(&document, &runs);
        let groups = group_runs(
            &runs,
            &[strong(0), strong(0), strong(2)],
            &boxes,
            &empty_grid(),
        );
        // Two groups: "Hello" (2 fragments) and "far" (1), because the gap to "far" is far
        // past a quarter em.
        assert_eq!(groups.len(), 2);
        assert_eq!((groups[0].first, groups[0].len), (0, 2));
        assert_eq!((groups[1].first, groups[1].len), (2, 1));
    }

    /// A grid with no characters: the seam predicate then never sees a generated space, so a
    /// unit test that is not about kern seams keeps the pre-item-4 behaviour.
    fn empty_grid() -> crate::editor::runmetrics::PdfiumCharGrid {
        crate::editor::runmetrics::PdfiumCharGrid {
            text: String::new(),
            chars: Vec::new(),
        }
    }

    /// P2.6 T26 item 4: the kerned word break. `Some -400 Word` at 15pt puts a zero-advance
    /// generated space between the two operands and advances the pen 6pt across the seam.
    #[test]
    fn a_kerned_word_break_reads_as_a_space() {
        let runs = vec![
            test_run("Some", 46.0, 15.0, "F1"),
            test_run("Word", 91.0, 15.0, "F1"),
        ];
        let span = |first, last, x0, x1| {
            Some(Pair {
                rect: 0,
                confidence: PairConfidence::Strong,
                span: Some(CharSpan {
                    first,
                    last,
                    x0,
                    x1,
                    y0: 0.0,
                    y1: 0.0,
                }),
                smallest_containing: true,
            })
        };
        let pairs = [span(0, 3, 46.0, 85.18), span(5, 8, 91.18, 127.01)];
        let grid = crate::editor::runmetrics::PdfiumCharGrid {
            text: "Some Word".to_string(),
            chars: vec![
                grid_char('S', 46.0, 10.01, 712.0, false),
                grid_char('o', 56.01, 8.34, 712.0, false),
                grid_char('m', 64.35, 12.49, 712.0, false),
                grid_char('e', 76.84, 8.34, 712.0, false),
                grid_char(' ', 91.18, 0.00, 712.0, true),
                grid_char('W', 91.18, 14.16, 712.0, false),
                grid_char('o', 105.34, 8.34, 712.0, false),
                grid_char('r', 113.68, 5.00, 712.0, false),
                grid_char('d', 118.68, 8.33, 712.0, false),
            ],
        };
        assert!(seam_is_word_space(0, 1, &runs, &pairs, &grid));
    }

    /// The counter-cases the predicate exists to reject. Each is a variant of the kern seam,
    /// so a change that widens the test is caught here rather than on a real document.
    #[test]
    fn a_seam_is_a_word_space_only_at_a_wide_generated_gap() {
        let runs = vec![
            test_run("Some", 46.0, 15.0, "F1"),
            test_run("Word", 91.0, 15.0, "F1"),
        ];
        let pair = |span: CharSpan| {
            Some(Pair {
                rect: 0,
                confidence: PairConfidence::Strong,
                span: Some(span),
                smallest_containing: true,
            })
        };
        let head = CharSpan {
            first: 0,
            last: 3,
            x0: 46.0,
            x1: 85.18,
            y0: 0.0,
            y1: 0.0,
        };
        let tail = CharSpan {
            first: 5,
            last: 8,
            x0: 91.18,
            x1: 127.01,
            y0: 0.0,
            y1: 0.0,
        };
        let grid = |between: crate::editor::runmetrics::PdfiumChar| {
            crate::editor::runmetrics::PdfiumCharGrid {
                text: String::new(),
                chars: vec![
                    grid_char('S', 46.0, 10.01, 712.0, false),
                    grid_char('o', 56.01, 8.34, 712.0, false),
                    grid_char('m', 64.35, 12.49, 712.0, false),
                    grid_char('e', 76.84, 8.34, 712.0, false),
                    between,
                    grid_char('W', 91.18, 14.16, 712.0, false),
                ],
            }
        };

        // The seam itself: a zero-advance generated space, 6pt wide.
        assert!(seam_is_word_space(
            0,
            1,
            &runs,
            &[pair(head), pair(tail)],
            &grid(grid_char(' ', 91.18, 0.00, 712.0, true))
        ));

        // A line break is not a word space.
        assert!(!seam_is_word_space(
            0,
            1,
            &runs,
            &[pair(head), pair(tail)],
            &grid(grid_char('\r', 91.18, 0.00, 712.0, true))
        ));

        // A space PDFium *laid out* (non-zero advance) is already a real glyph; inserting one
        // would double it.
        assert!(!seam_is_word_space(
            0,
            1,
            &runs,
            &[pair(head), pair(tail)],
            &grid(grid_char(' ', 85.18, 6.00, 712.0, true))
        ));

        // A narrow seam: the compressed-face artifact (`m o n th`), not a word break.
        let narrow_tail = CharSpan {
            first: 5,
            last: 8,
            x0: 86.18,
            x1: 122.01,
            y0: 0.0,
            y1: 0.0,
        };
        assert!(!seam_is_word_space(
            0,
            1,
            &runs,
            &[pair(head), pair(narrow_tail)],
            &grid(grid_char(' ', 86.18, 0.00, 712.0, true))
        ));

        // Bytes that already carry the whitespace: the separator is not doubled.
        let padded = vec![
            test_run("Some ", 46.0, 15.0, "F1"),
            test_run("Word", 91.0, 15.0, "F1"),
        ];
        assert!(!seam_is_word_space(
            0,
            1,
            &padded,
            &[pair(head), pair(tail)],
            &grid(grid_char(' ', 91.18, 0.00, 712.0, true))
        ));
    }

    #[test]
    fn a_weak_pair_is_never_merged_and_an_unpaired_run_stays_visible() {
        let document = testpdf::simple_winansi();
        let runs = vec![
            test_run("He", 72.0, 12.0, "F1"),
            test_run("llo", 78.0, 12.0, "F1"),
            test_run("solo", 200.0, 12.0, "F1"),
        ];
        let weak = Some(Pair {
            rect: 0,
            confidence: PairConfidence::Weak,
            span: None,
            smallest_containing: true,
        });
        let boxes = group_boxes(&document, &runs);
        let groups = group_runs(&runs, &[weak, weak, None], &boxes, &empty_grid());
        // One group per run: the weak pair is not merged, and the unpaired run is still
        // reported as a singleton so the picker can name its refusal (T21).
        assert_eq!(groups.len(), 3);
        assert!(groups.iter().all(|group| group.len == 1));
    }

    /// P2.4.2 T22: a group whose union box is line-sized for the group's own span is
    /// box-suspicious — the 0.4.1 `ence` orphan against a whole-line box. Two per-glyph
    /// fragments that *tile* their shared word box are not.
    /// P2.7.4 Q2: a box's extent must be read along the run's advance axis. The `rotated_text`
    /// fixture's box is (282.31,102.11)-(300.43,213.52): 18.12pt wide in page `x` (the glyph
    /// height) but 111.41pt long along a 90 degree advance. Handing the width gate the former
    /// would refuse every replacement that actually fits.
    #[test]
    fn a_box_is_measured_along_the_advance_axis_not_page_x() {
        let rect = crate::editor::runmetrics::PdfiumRun {
            text: "ROTATED".to_string(),
            font_name: "Helvetica".to_string(),
            font_size: 24.0,
            x0: 282.312,
            y0: 102.112,
            x1: 300.432,
            y1: 213.52,
            width: 18.12,
        };
        let turned = RunFrame::from_vectors((0.0, 1.0), (-1.0, 0.0));
        let (lo, hi) = rect_along(&rect, turned);
        assert!(
            (hi - lo - 111.408).abs() < 0.01,
            "turned extent was {}; the page-x extent would be 18.12",
            hi - lo
        );
        // And the page frame still reads the same box as 18.12 wide.
        let (lo, hi) = rect_along(&rect, RunFrame::PAGE);
        assert!((hi - lo - 18.12).abs() < 0.01);
    }

    #[test]
    fn a_group_with_a_line_sized_box_is_suspicious() {
        let document = testpdf::simple_winansi();
        let head = test_run("He", 72.0, 12.0, "F1");
        let tail = test_run("llo", 72.0 + head.advance, 12.0, "F1");
        let runs = vec![head, tail];
        let strong = |rect: usize| {
            Some(Pair {
                rect,
                confidence: PairConfidence::Strong,
                span: None,
                smallest_containing: true,
            })
        };
        let pairs = [strong(0), strong(0)];
        let group = RunGroup::new(0, 2);

        // A word box the two fragments tile: not suspicious.
        let mut tiled = group_boxes(&document, &runs);
        tiled[0].x1 = 90.0;
        tiled[0].width = 18.0;
        tiled[1].x0 = 72.0;
        tiled[1].x1 = 90.0;
        tiled[1].width = 18.0;
        assert!(!group_box_suspicious(
            &document, 0, &runs, &pairs, &tiled, &group
        ));

        // A line box ten times their span: suspicious — this is the orphan's pair.
        let mut line_sized = tiled.clone();
        line_sized[0].x1 = 72.0 + 200.0;
        line_sized[0].width = 200.0;
        line_sized[1].x1 = 72.0 + 200.0;
        line_sized[1].width = 200.0;
        assert!(group_box_suspicious(
            &document,
            0,
            &runs,
            &pairs,
            &line_sized,
            &group
        ));
    }

    /// P2.4.3 T23b: the gap between two fragments is read from PDFium's character grid when
    /// both spans are available — exact for every font class, including one with no metrics.
    #[test]
    fn the_gap_is_the_char_grid_span_when_both_spans_are_available() {
        use crate::editor::runmetrics::CharSpan;
        let head = test_run("DataSci", 72.0, 12.0, "F1");
        // Placed so the *approximation* would call this a wide gap: the head measures 42pt
        // (0.5em/glyph) where its rendered span is 50.4pt.
        let next = test_run("ence", 122.4, 12.0, "F1");
        let head_span = CharSpan {
            first: 0,
            last: 6,
            x0: 72.0,
            x1: 72.0 + 50.4,
            y0: 0.0,
            y1: 0.0,
        };
        let next_span = CharSpan {
            first: 7,
            last: 10,
            x0: 122.4,
            x1: 122.4 + 24.0,
            y0: 0.0,
            y1: 0.0,
        };
        // Char-grid: gap = 0, the chain is whole.
        assert!(
            mergeable(&head, &next, false, Some(head_span), Some(next_span)),
            "the rendered seam is a zero gap"
        );
        // Without the grid the approximation inflates the head and breaks the chain — the
        // exact 0.4.2 field failure this test pins the cure for.
        assert!(
            !mergeable(&head, &next, false, None, None),
            "the approximation breaks the same seam"
        );
    }

    /// P2.4.3 T23a: a span from the grid also supplies the width quota, replacing both the
    /// approximation and the unmeasurable refusal.
    #[test]
    fn the_char_grid_span_is_the_width_quota() {
        // A span with a box the group fills: the quota is the span, not the box.
        match resolve_quota(Some(84.4), Some(84.4), true, true) {
            Quota::Span { width, suspicious } => {
                assert_eq!(width, 84.4);
                assert!(!suspicious);
            }
            _ => panic!("a span is always the quota"),
        }
    }

    /// P2.4.3 T23c: the full preference order, one branch per arm.
    #[test]
    fn the_width_quota_follows_the_documented_preference_order() {
        // (1) the span wins whenever it exists, even for a strong pair with a plausible box —
        // T22's rule, preserved: the box never overrides a real span.
        match resolve_quota(Some(20.0), Some(20.5), true, true) {
            Quota::Span { width, .. } => assert_eq!(width, 20.0),
            _ => panic!("the span is clause 1"),
        }

        // A span the box dwarfs is suspicious: the box was a line, the quota is the span.
        match resolve_quota(Some(24.0), Some(127.0), true, true) {
            Quota::Span { width, suspicious } => {
                assert_eq!(width, 24.0);
                assert!(
                    suspicious,
                    "a line-sized box against a 24pt span is suspicious"
                );
            }
            _ => panic!("a span is clause 1"),
        }

        // (2) no span, a strong pair whose box is the smallest containing one: the box is the
        // run's own ink, so it supplies the quota (T23c's restored `course`/`online` case).
        match resolve_quota(None, Some(38.0), true, true) {
            Quota::Box(width) => assert_eq!(width, 38.0),
            _ => panic!("clause 2 supplies the box"),
        }

        // …but not when the box is not the smallest one containing the run: it may be a line.
        match resolve_quota(None, Some(38.0), false, true) {
            Quota::Unmeasurable => {}
            _ => panic!("a non-smallest box must not supply the quota"),
        }

        // …and not from a weak pair, whose box is suspect for that reason too.
        match resolve_quota(None, Some(38.0), true, false) {
            Quota::Unmeasurable => {}
            _ => panic!("a weak pair must not supply the quota"),
        }

        // (3) nothing measurable: refuse (T23d), unchanged from P2.4.2.
        match resolve_quota(None, None, false, false) {
            Quota::Unmeasurable => {}
            _ => panic!("with no measurement the run refuses"),
        }
    }

    /// P2.4.3 T23c: the "smallest containing box" test that clause 2 rests on.
    #[test]
    fn only_the_smallest_containing_box_may_supply_the_quota() {
        use crate::editor::runmetrics::PdfiumRun;
        let box_at = |x0: f32, x1: f32| PdfiumRun {
            text: "x".to_string(),
            font_name: "ABCDEE+Monaco".to_string(),
            font_size: 12.0,
            x0,
            y0: 700.0,
            x1,
            y1: 712.0,
            width: x1 - x0,
        };
        let run = test_run("DataSci", 72.0, 12.0, "F1");
        let tol = origin_tolerance(run.font_size);

        // One box only: it is trivially the smallest.
        let rects = vec![box_at(72.0, 122.4)];
        assert!(smallest_containing(&run, 0, &rects, tol));

        // A word box and a line box both containing the run: the word box is the smallest, so
        // the orphan's line box (index 1) is *not*.
        let rects = vec![box_at(72.0, 122.4), box_at(72.0, 500.0)];
        assert!(
            smallest_containing(&run, 0, &rects, tol),
            "the word box is the smallest containing box"
        );
        assert!(
            !smallest_containing(&run, 1, &rects, tol),
            "the line box is not: only a larger one contains the run"
        );
    }

    /// The page stream's operations, encoded — the thing an undo either restores exactly or does
    /// not. Compared as bytes because that is what `write_level` writes.
    fn page_content_bytes(document: &lopdf::Document, page: lopdf::ObjectId) -> Vec<u8> {
        textlocate::read_level(document, page, &[])
            .expect("the page has content")
            .encode()
            .expect("content encodes")
    }

    /// R-6 (A10): a replacement wider than the run's own advance but narrow enough for the line
    /// reaches the document through the edit path, and its inverse restores the exact pre-edit
    /// bytes.
    ///
    /// Today `edit()` refuses this at the `fits-width` gate and `reflow_tj_array` is reachable
    /// only from its own module's tests. That is the state this test exists to end (§5.3 accepts
    /// a guard with no caller, but the reflow itself must be wired before A10 can pass on a real
    /// document).
    #[test]
    fn a_reflow_edit_reaches_the_document_and_its_inverse_restores_it() {
        let mut document = testpdf::reflow_line(false);
        let page = page_id(&document, 0).expect("page 0");
        let before = document.clone();

        let runs = textlocate::locate_runs(&document, page).expect("runs");
        let target = runs
            .iter()
            .find(|run| run.text.trim() == "ALPHA")
            .expect("the fixture's first run")
            .clone();

        // PDFium would measure the replacement wider than the run's own advance — that is what
        // makes this a reflow rather than a same-width edit. The plain suite has no PDFium, so
        // the measurement is supplied, as it is throughout this module.
        let measure = measure_fixed(target.advance + 60.0);
        let outcome = edit(
            &mut document,
            &request(&target, "ALPHA ALPHA", target.advance, &measure),
        )
        .expect("a wider replacement that fits is a reflow, not a refusal");

        // The write must be the reflow's own vector leg. Without this the rest of the test would
        // also pass on a byte-level edit that happened to write the same bytes, and the assertion
        // below would be checking the wrong machinery.
        assert!(
            outcome.inverse.ops.is_some(),
            "the inverse of a reflow is a vector leg, not an operand's bytes"
        );

        // D-2: the copy is what changed. `edit()` is handed the loaded copy, and the original
        // this test kept must still hold its own bytes.
        assert_ne!(
            page_content_bytes(&document, page),
            page_content_bytes(&before, page),
            "the reflow must reach the document handed to edit()"
        );

        revert(&mut document, &outcome.inverse).expect("the inverse replays");
        assert_eq!(
            page_content_bytes(&document, page),
            page_content_bytes(&before, page),
            "one undo restores the exact pre-edit stream"
        );
    }

    #[test]
    fn edits_a_simple_font_run_when_it_fits() {
        let mut document = testpdf::simple_winansi();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        let measure = measure_fixed(30.0);

        let outcome = edit(&mut document, &request(&run, "BRAVO", 38.7, &measure)).unwrap();

        assert_eq!(outcome.inverse.old_bytes, b"ALPHA");
        assert_eq!(outcome.inverse.new_bytes, b"BRAVO");
        // The run's own font was kept: no substitution, no note (T11/T10).
        assert!(outcome.substitution.is_none());
        assert!(outcome.note.is_none());
    }

    /// P2.7.5: a Type0 run *without* `/ToUnicode` is still refused at gate (a) — its codes
    /// cannot be read back, so no replacement can be shown to be what the user typed. The
    /// fixture has no CMap, which is now the only thing this gate refuses.
    #[test]
    fn refuses_a_cid_font_without_tounicode() {
        let mut document = testpdf::cid_identity_page();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        let measure = measure_fixed(10.0);

        let error = edit(&mut document, &request(&run, "EDIT", 100.0, &measure)).unwrap_err();
        assert_eq!(error.code(), "TEXT_RUN_NOT_EDITABLE");
        assert!(error.to_string().contains("font-encoding"), "{error}");
    }

    /// P2.7.5: the positive case the old gate made impossible — a Type0 run whose font carries a
    /// `/ToUnicode` is editable, and the replacement is written as two-byte codes.
    #[test]
    fn edits_a_cid_font_through_its_tounicode() {
        let mut document = testpdf::cid_tounicode_page();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        assert!(font_admissibility(&resolve_gates(&document, 0, &run).unwrap()).editable);

        let measure = measure_fixed(10.0);
        let outcome = edit(&mut document, &request(&run, "BC", 100.0, &measure)).unwrap();
        assert!(outcome.substitution.is_none());

        let after = textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap();
        assert_eq!(after[0].text, "BC");
        assert_eq!(after[0].bytes, vec![0x00, 0x02, 0x00, 0x03]);
    }

    /// Stage 2 T14: a subset font is no longer refused by gate (c). With no embedded
    /// program to inspect (`subset_font_page` has none), the run is *not* covered, so
    /// MECH-A substitutes Helvetica and the edit succeeds — where Stage 1 refused.
    #[test]
    fn substitutes_a_subset_font_rather_than_refusing_it() {
        let mut document = testpdf::subset_font_page();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        let measure = measure_fixed(10.0);

        let outcome = edit(&mut document, &request(&run, "EDIT", 100.0, &measure)).unwrap();
        assert_eq!(outcome.substitution.as_deref(), Some("Helvetica"));
        assert!(outcome.note.as_deref().unwrap().contains("substituting"));
        assert!(
            outcome.inverse.font_swap.is_some(),
            "the /Tf swap must be recorded"
        );
    }

    /// O-ST2-4: the same run with substitution off refuses `SUBSTITUTE_REFUSED`.
    #[test]
    fn refuses_a_subset_font_when_substitution_is_off() {
        let mut document = testpdf::subset_font_page();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        let measure = measure_fixed(10.0);
        let mut req = request(&run, "EDIT", 100.0, &measure);
        req.allow_substitution = false;

        let error = edit(&mut document, &req).unwrap_err();
        assert_eq!(error.code(), "SUBSTITUTE_REFUSED");
    }

    /// P2.7.4: a rotated run is **editable**, and its quota is its own advance (114.67pt),
    /// not the horizontal extent of its box (18.12pt). The latter is the glyph height, so
    /// trusting it would refuse every replacement that actually fits.
    ///
    /// Replaces the H0/T-7 refusal tests: the refusal those asserted is exactly what this
    /// phase removes, so they are rewritten to guard the capability rather than deleted.
    #[test]
    fn a_rotated_run_is_editable_with_its_own_advance_as_quota() {
        let mut document = testpdf::rotated_text();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        assert!(
            !run.frame.is_horizontal(),
            "fixture must be turned for this test to mean anything"
        );
        let expected = run.advance_exact.unwrap_or(run.advance);

        let gates = resolve_gates(&document, 0, &run).unwrap();
        let verdict = font_admissibility(&gates);
        assert!(verdict.editable, "rotation is measured now, not refused");
        assert_eq!(verdict.gate, None);

        // A replacement that fits is written; one that does not refuses with both numbers.
        // The fitting edit runs on a copy: writing it replaces the operand, after which the
        // run is addressed by bytes that no longer exist.
        let measure = measure_fixed(expected * 0.5);
        edit(
            &mut document.clone(),
            &request(&run, "CHANGED", expected, &measure),
        )
        .expect("a replacement half the run's own advance must fit");

        let measure = measure_fixed(expected * 2.0);
        let error = edit(&mut document, &request(&run, "CHANGED", expected, &measure)).unwrap_err();
        assert_eq!(error.code(), "TEXT_RUN_NOT_EDITABLE");
        assert!(
            error.to_string().contains("fits-width"),
            "a too-wide replacement must refuse on width, not geometry: {error}"
        );
        assert!(
            error.to_string().contains("114.7"),
            "the refusal must quote the run's own advance, not its box height: {error}"
        );
    }

    /// The same capability when the rotation comes from the graphics matrix rather than `Tm`.
    /// T-7 widened the *detection* to the composed matrix; this phase widens what detection
    /// unlocks, so both routes must end up editable.
    #[test]
    fn a_run_rotated_by_the_graphics_matrix_is_editable() {
        let document = testpdf::rotated_by_graphics_matrix();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        assert!(!run.frame.is_horizontal());

        let gates = resolve_gates(&document, 0, &run).unwrap();
        assert!(font_admissibility(&gates).editable);

        let expected = run.advance_exact.unwrap_or(run.advance);
        let measure = measure_fixed(expected * 0.5);
        edit(
            &mut document.clone(),
            &request(&run, "CHANGED", expected, &measure),
        )
        .expect("a `cm` rotation is measured no differently from a `Tm` one");
    }

    /// Q5: mirroring keeps a refusal. The advance axis exists, but the glyphs run counter to
    /// it, so a replacement would be drawn reflected. The gate must name *that*, and the write
    /// path must refuse identically when a caller skips the picker.
    #[test]
    fn a_mirrored_run_refuses_as_mirrored() {
        let mut document = testpdf::mirrored_by_graphics_matrix();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        assert!(run.frame.is_mirrored(), "fixture must be mirrored");

        let gates = resolve_gates(&document, 0, &run).unwrap();
        let verdict = font_admissibility(&gates);
        assert!(!verdict.editable);
        assert_eq!(verdict.gate.as_deref(), Some("mirrored-text"));

        let measure = measure_fixed(10.0);
        let error = edit(&mut document, &request(&run, "X", 100.0, &measure)).unwrap_err();
        assert_eq!(error.code(), "TEXT_RUN_NOT_EDITABLE");
        assert!(error.to_string().contains("mirrored-text"), "{error}");
    }

    /// The PDFlib idiom: `cm [1 0 0 -1 0 841]` with `Tz -100`. The two negatives cancel, the
    /// text renders upright, and the run must be admissibly editable rather than mirrored.
    ///
    /// Measured against poppler with four synthetic pages: this combination renders upright,
    /// while the same flip with `Tz +100` renders reflected. Handedness taken from the axes
    /// alone calls both mirrored, which is what refused a real 82-run tax document.
    #[test]
    fn a_flipped_form_with_negative_tz_is_upright_and_editable() {
        let document = testpdf::pdflib_flip_with_negative_tz();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        assert!(
            !run.frame.is_mirrored(),
            "a flip cancelled by negative Tz is upright: det(tm x ctm) = -1, Tz = -100"
        );

        let gates = resolve_gates(&document, 0, &run).unwrap();
        assert_eq!(
            font_admissibility(&gates).gate,
            None,
            "the run must reach the font gates, not be refused as mirrored"
        );
    }

    /// The control for the test above: the same flip with `Tz +100` is genuinely reflected.
    /// Without this, deleting the handedness test entirely would still pass the guard.
    #[test]
    fn a_flipped_form_with_positive_tz_is_mirrored() {
        let document = testpdf::flip_with_positive_tz();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        assert!(run.frame.is_mirrored());
        assert_eq!(
            font_admissibility(&resolve_gates(&document, 0, &run).unwrap())
                .gate
                .as_deref(),
            Some("mirrored-text")
        );
    }

    /// `Tz 0` collapses the advance, so the run has no direction and no handedness. It must
    /// refuse — there is no width to replace — but as `degenerate-text`, not `mirrored-text`.
    #[test]
    fn a_flipped_form_with_zero_tz_is_degenerate_not_mirrored() {
        let document = testpdf::flip_with_zero_tz();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        assert!(run.frame.is_degenerate());
        assert!(
            !run.frame.is_mirrored(),
            "zero scale has no handedness; calling it mirrored would name the wrong cause"
        );
        assert_eq!(
            font_admissibility(&resolve_gates(&document, 0, &run).unwrap())
                .gate
                .as_deref(),
            Some("degenerate-text")
        );
    }

    /// A 180-degree rotation has `det +1` and `Tz +100`: upside down, but not mirrored. The
    /// empirical table distinguished this from a flip, so the predicate must too. The advance
    /// axis points left, which is a *measurement* limitation (`is_horizontal`), not mirroring.
    #[test]
    fn a_half_turn_is_not_mirrored() {
        let document = testpdf::upright_upside_down_by_rotation();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        assert!(
            !run.frame.is_mirrored(),
            "a half turn preserves handedness; only a reflection reverses it"
        );
        assert_eq!(run.frame.advance.x, -1.0, "the pen travels leftward");
    }

    /// The tolerance must scale with the *magnitude* of the size. PDFlib writes `-12 Tf`, and
    /// without `abs` a 12pt run got the 0.5pt floor instead of 3pt.
    #[test]
    fn the_origin_tolerance_uses_the_absolute_font_size() {
        assert_eq!(origin_tolerance(-12.0), 3.0);
        assert_eq!(origin_tolerance(12.0), 3.0);
        assert_eq!(
            origin_tolerance(-1.0),
            0.5,
            "the floor still applies to small sizes"
        );
    }

    /// The picker must reach the mirrored verdict, not overwrite it with `run-mismatch` when
    /// no PDFium box is supplied: geometry wins, exactly as H0.2 required for rotation.
    #[test]
    fn a_mirrored_run_refuses_as_mirrored_not_as_unpaired() {
        let document = testpdf::mirrored_by_graphics_matrix();
        let described = describe_runs(
            &document,
            0,
            &[],
            &crate::editor::runmetrics::PdfiumCharGrid {
                text: String::new(),
                chars: Vec::new(),
            },
        )
        .unwrap();

        assert_eq!(described.len(), 1);
        assert!(!described[0].admissibility.editable);
        assert_eq!(
            described[0].admissibility.gate.as_deref(),
            Some("mirrored-text"),
            "a mirrored run must refuse for its geometry, not for a missing box"
        );
    }

    /// The control for the test above: a `cm` that only translates must not be refused as
    /// rotated, so the wider detection did not start refusing ordinary pages.
    ///
    /// This test used to be named `..._stays_editable` and asserted only that the *font* gates
    /// passed. That was true and irrelevant: the run was refused end-to-end as `run-mismatch`,
    /// because `page_origin` was the text-space origin and never met PDFium's box. A test whose
    /// name makes a claim its body never checks is worse than no test, so this one now asserts
    /// the composition that actually decides editability. The end-to-end verdict is covered by
    /// `a_translated_run_is_editable_end_to_end` in `tests/textedit_gates.rs`, which needs
    /// PDFium and so cannot live here.
    /// P2.7.4: the write path must compare a **page-space** replacement width against the
    /// page-space quota. The replacement is measured by the font in text space, so under a
    /// scale-2 CTM it needs doubling before the comparison; forgetting that accepts a
    /// replacement twice as wide as the space it has to fit, which is silent corruption rather
    /// than a refusal.
    ///
    /// The run is re-located from the document inside `edit`, so the scale must come from the
    /// file's own `cm` and not from a field this test sets — otherwise the test would be
    /// asserting against its own fixture rather than the code path.
    #[test]
    fn the_width_gate_compares_page_space_to_page_space() {
        let measure = measure_fixed(10.0);
        // `measure_fixed(10.0)` reports a flat 10pt, so the replacement is 10pt in text space
        // and 20pt of page under a scale-2 `cm`. A 15pt quota separates the two.
        let quota = 15.0;

        let mut identity = testpdf::unrotated_text();
        let plain =
            textlocate::locate_runs(&identity, page_id(&identity, 0).unwrap()).unwrap()[0].clone();
        assert_eq!(plain.page_scale, Some(1.0));
        assert!(
            edit(&mut identity, &request(&plain, "WWWW", quota, &measure)).is_ok(),
            "10pt of text fits a 15pt quota, so the unscaled case must stay editable"
        );

        let mut scaled = testpdf::scaled_by_graphics_matrix(2.0);
        let run =
            textlocate::locate_runs(&scaled, page_id(&scaled, 0).unwrap()).unwrap()[0].clone();
        assert_eq!(
            run.page_scale,
            Some(2.0),
            "the fixture's cm must be seen as a uniform scale of 2"
        );
        let error = edit(&mut scaled, &request(&run, "WWWW", quota, &measure)).unwrap_err();
        assert_eq!(
            error.code(),
            "TEXT_RUN_NOT_EDITABLE",
            "20pt of page-space ink must not be accepted against a 15pt quota: {error}"
        );
    }

    /// P2.7.4: when the char grid cannot locate a fragment, the quota falls back to in-file
    /// font metrics — which are **text space**. A scaled run must have that fallback carried
    /// into page space, or the gate compares a text-space budget to a page-space replacement.
    ///
    /// `group_span` needs no PDFium, so this covers the branch the end-to-end fixtures cannot:
    /// they always have a grid, which is exactly why `metric_span * scale` survived a mutation
    /// until this test existed.
    #[test]
    fn the_metric_fallback_is_scaled_into_page_space() {
        let document = testpdf::unrotated_text();
        let mut run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        run.page_scale = Some(3.0);

        let group = RunGroup::new(0, 1);
        // No pair means no grid span, so the in-file metric is the only measurable path.
        let span = group_span(&document, 0, std::slice::from_ref(&run), &[None], &group)
            .expect("Helvetica on a Type1 font has metrics");
        let unscaled = measured_span(&document, 0, &run).expect("in-file metrics");
        assert!(
            (span - unscaled * 3.0).abs() < 1e-3,
            "fallback span {span:.3}pt is not the text-space width {unscaled:.3}pt times the \
             page scale 3.0; the units bug is back"
        );

        // A collapsed advance axis has nothing to scale, and that is the only `None` left:
        // reporting unmeasurable rather than guessing a factor.
        run.page_scale = None;
        assert_eq!(
            group_span(&document, 0, std::slice::from_ref(&run), &[None], &group),
            None
        );
    }

    /// A7's skew half (fixed 2026-10-26): a **sheared** frame was measured from the char grid,
    /// whose boxes are axis-aligned in page space. The box of a sheared glyph is the bounding
    /// box of the sheared ink, wider than the advance by `|shear| x glyph height` — measured
    /// 124.88pt for a 114.67pt line at 20 degrees of x-shear. The quota grew with the shear
    /// angle, so a replacement that overprinted past the run was accepted.
    ///
    /// The font metric is exact and the advance axis converts it. This asserts the number, not
    /// merely that a span exists.
    #[test]
    fn a_sheared_run_uses_its_metric_not_the_axis_aligned_grid_box() {
        let document = testpdf::unrotated_text();
        let mut run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        let exact = measured_span(&document, 0, &run).expect("Helvetica has metrics");

        // 20 degrees of x-shear: `cm [1 0 tan(20) 1]`. The advance axis is unchanged, so the
        // page-space advance is the text-space one.
        run.frame = RunFrame::from_vectors((1.0, 0.0), (0.36397, 1.0));
        run.page_scale = Some(1.0);
        assert!(!run.frame.is_orthogonal(), "the fixture must be sheared");

        let group = RunGroup::new(0, 1);
        let sheared = group_span(&document, 0, std::slice::from_ref(&run), &[None], &group)
            .expect("a sheared run is still measurable from its metrics");
        assert!(
            (sheared - exact).abs() < 1e-3,
            "sheared quota {sheared:.2}pt must be the {exact:.2}pt advance, not the inflated \
             grid extent (124.88pt measured at this angle)"
        );

        // A shear that also scales the advance axis converts by that axis alone, not by a
        // uniform factor (which does not exist here).
        run.frame = RunFrame::from_vectors((2.0, 0.0), (0.36397, 1.0));
        run.page_scale = Some(2.0);
        let scaled = group_span(&document, 0, std::slice::from_ref(&run), &[None], &group)
            .expect("measurable");
        assert!(
            (scaled - exact * 2.0).abs() < 1e-3,
            "the advance axis is 2x, so the quota must be {:.2}pt; got {scaled:.2}pt",
            exact * 2.0
        );
    }

    /// An **orthogonal** frame still reads the grid, which is the oracle for the subsets whose
    /// in-file metrics are missing. The shear rule must not quietly downgrade every run to the
    /// metric fallback: that would change every rotated measurement the phase already shipped.
    #[test]
    fn an_orthogonal_run_still_prefers_the_grid_span() {
        let frame = RunFrame::from_vectors((0.0, 1.0), (-1.0, 0.0));
        assert!(frame.is_orthogonal());
        assert!(
            !frame.is_horizontal(),
            "the fixture must be turned, not upright"
        );

        let page = RunFrame::PAGE;
        assert!(page.is_orthogonal());
        // A shear of a tenth of a degree is still a shear; the tolerance is a rounding guard,
        // not a licence to treat an oblique frame as orthogonal.
        assert!(!RunFrame::from_vectors((1.0, 0.0), (0.02, 1.0)).is_orthogonal());
    }

    #[test]
    fn a_run_translated_by_the_graphics_matrix_is_not_refused_as_rotated() {
        let document = testpdf::translated_by_graphics_matrix();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        assert_eq!(run.frame, RunFrame::PAGE);
        let gates = resolve_gates(&document, 0, &run).unwrap();
        assert!(
            !gates.mirrored,
            "a translating cm must not be refused as mirrored"
        );
        assert!(
            font_admissibility(&gates).editable,
            "the font gates must still accept it: {:?}",
            font_admissibility(&gates)
        );

        // The fixture's `cm` translates by `(100, 50)`; the pen is at `(72, 700)`. The page-space
        // origin must reflect that, or pairing cannot find the ink PDFium drew.
        assert_eq!(run.origin, (72.0, 700.0));
        assert_eq!(run.page_origin, (172.0, 750.0));
    }

    /// The control for the refusal above: the same text in an axis-aligned matrix stays
    /// editable, so H0 did not make ordinary pages refuse.
    ///
    /// The edit itself is what decides that, so the edit is what this asserts. Checking only
    /// `font_admissibility` would restate the fixture rather than the outcome: the run could be
    /// refused for a transform reason and this test would still pass.
    #[test]
    fn an_axis_aligned_run_stays_editable() {
        let mut document = testpdf::unrotated_text();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        assert_eq!(run.frame, RunFrame::PAGE);
        let measure = measure_fixed(10.0);
        assert!(
            edit(&mut document, &request(&run, "EDITED", 200.0, &measure)).is_ok(),
            "an axis-aligned run must remain editable"
        );
    }

    #[test]
    fn refuses_an_unroundtrippable_encoding_with_gate_b() {
        let mut document = testpdf::roundtrip_fail_page();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        // The single run is the byte that does not round-trip, so its own gate fails and
        // the run is not editable even before the replacement is considered.
        let gates = resolve_gates(&document, 0, &run).unwrap();
        let verdict = font_admissibility(&gates);
        assert!(!verdict.editable);
        assert_eq!(verdict.gate.as_deref(), Some("encoding-round-trip"));

        let measure = measure_fixed(10.0);
        let error = edit(&mut document, &request(&run, "x", 100.0, &measure)).unwrap_err();
        assert_eq!(error.code(), "TEXT_RUN_NOT_EDITABLE");
        assert!(error.to_string().contains("encoding-round-trip"), "{error}");
    }

    #[test]
    fn refuses_too_wide_with_both_measured_widths() {
        let mut document = testpdf::simple_winansi();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        // 38.7pt available, 41.3pt needed: the design's worked example (O1).
        let measure = measure_fixed(41.3);

        let error = edit(&mut document, &request(&run, "ALPHABETIC", 38.7, &measure)).unwrap_err();
        assert_eq!(error.code(), "TEXT_RUN_NOT_EDITABLE");
        let message = error.to_string();
        assert!(
            message.contains("41.3"),
            "must report the needed width: {message}"
        );
        assert!(
            message.contains("38.7"),
            "must report the available width: {message}"
        );
        assert!(message.contains("fits-width"), "{message}");
    }

    #[test]
    fn allows_a_replacement_within_the_rounding_tolerance() {
        // 1% of 100pt is 1pt, so 100.9pt must pass: metric rounding between font
        // programs is real and refusing here would make the feature feel broken.
        assert!(width_refusal(100.0, 100.9).is_none());
        // 101.1pt is past both the 0.5pt floor and the 1% band, so it is refused.
        assert!(width_refusal(100.0, 101.1).is_some());
        // At small widths the 0.5pt floor dominates.
        assert!(width_refusal(10.0, 10.4).is_none());
        assert!(width_refusal(10.0, 10.6).is_some());
    }

    /// P2.6 T26: a selection is a range of whole runs, validated as one span.
    #[test]
    fn a_run_range_is_validated_as_one_contiguous_same_style_span() -> Result<(), String> {
        let measure = measure_fixed(30.0);
        let head = test_run("Alpha", 10.0, 12.0, "Times");
        let mut middle = test_run("Beta", 40.0, 12.0, "Times");
        middle.id.op_index = 1;
        let mut tail = test_run("Gamma", 60.0, 12.0, "Times");
        tail.id.op_index = 2;
        let all = vec![head.clone(), middle.clone(), tail.clone()];
        let references = |runs: &[RawRun]| {
            runs.iter()
                .map(|run| FragmentRef {
                    run_id: run.id.clone(),
                    text: run.text.clone(),
                })
                .collect::<Vec<_>>()
        };

        let mut req = request(&head, "Alpha Beta", 100.0, &measure);
        req.range = references(&[middle.clone(), tail.clone()]);
        let writes = match validate_run_range(&all, &head, &req) {
            Ok(writes) => writes,
            Err(error) => return Err(error.to_string()),
        };
        assert_eq!(writes.len(), 2);
        assert_eq!(writes[0].id, middle.id);
        assert!(
            writes.iter().all(|write| write.new_bytes.is_empty()),
            "range runs are cleared, not rewritten"
        );

        // A different typeface anywhere in the range is a mixed selection. The range
        // reference resolves against the document's runs, so the document must hold the
        // different-style run — that is what makes the check meaningful.
        let mut other = tail.clone();
        other.style_class = "Helvetica".to_string();
        let mixed = vec![head.clone(), middle.clone(), other.clone()];
        let mut req = request(&head, "Alpha", 100.0, &measure);
        req.range = references(&[middle.clone(), other.clone()]);
        match validate_run_range(&mixed, &head, &req) {
            Err(error) => {
                assert_eq!(error.code(), "TEXT_RUN_NOT_EDITABLE");
                assert!(error.to_string().contains("selection-range"), "{error}");
            }
            Ok(_) => return Err("a mixed-typeface range must be refused".to_string()),
        }

        // So is a run that moved to another baseline (a wrapped line).
        let mut wrapped = tail.clone();
        wrapped.origin.1 -= 14.0;
        let shifted = vec![head.clone(), middle.clone(), wrapped.clone()];
        let mut req = request(&head, "Alpha", 100.0, &measure);
        req.range = references(&[wrapped]);
        assert!(validate_run_range(&shifted, &head, &req).is_err());

        // And so is an out-of-order or stale reference.
        let mut req = request(&head, "Alpha", 100.0, &measure);
        req.range = references(&[tail.clone(), middle.clone()]);
        assert!(validate_run_range(&all, &head, &req).is_err());

        let mut req = request(&head, "Alpha", 100.0, &measure);
        req.range = vec![FragmentRef {
            run_id: middle.id.clone(),
            text: "not what is there".to_string(),
        }];
        match validate_run_range(&all, &head, &req) {
            Err(error) => assert_eq!(error.code(), "TEXT_RUN_MISMATCH"),
            Ok(_) => return Err("a stale range reference must be refused".to_string()),
        }
        Ok(())
    }

    #[test]
    fn refuses_when_the_run_no_longer_matches() {
        let mut document = testpdf::simple_winansi();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        let measure = measure_fixed(30.0);
        let mut req = request(&run, "BRAVO", 100.0, &measure);
        req.expected = "SOMETHING ELSE".to_string();

        let error = edit(&mut document, &req).unwrap_err();
        assert_eq!(error.code(), "TEXT_RUN_MISMATCH");
    }

    #[test]
    fn revert_restores_the_previous_bytes() {
        let mut document = testpdf::simple_winansi();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        let measure = measure_fixed(30.0);

        let outcome = edit(&mut document, &request(&run, "BRAVO", 100.0, &measure)).unwrap();

        revert(&mut document, &outcome.inverse).unwrap();

        let after = textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap();
        assert_eq!(after[0].text, "ALPHA");
    }

    /// Stage 2 T16: undoing a *substituting* edit restores both the text and the font.
    #[test]
    fn revert_restores_the_font_after_a_substitution() {
        let mut document = testpdf::subset_font_page();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        let measure = measure_fixed(10.0);

        let outcome = edit(&mut document, &request(&run, "EDIT", 100.0, &measure)).unwrap();
        assert!(outcome.inverse.font_swap.is_some());

        // The substitute is now in force; the run reads through WinAnsi and is "EDIT".
        let substituted =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap();
        assert_eq!(substituted[0].text, "EDIT");

        revert(&mut document, &outcome.inverse).unwrap();

        let restored = textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap();
        assert_eq!(restored[0].text, "SUBSET");
    }

    #[test]
    fn revert_refuses_when_the_bytes_changed_since() {
        let mut document = testpdf::simple_winansi();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        let measure = measure_fixed(30.0);
        let outcome = edit(&mut document, &request(&run, "BRAVO", 100.0, &measure)).unwrap();

        // Simulate a later, unrelated edit: the inverse's `new_bytes` are no longer there.
        let stale = ContentOperation {
            new_bytes: b"SOMETHING ELSE".to_vec(),
            ..outcome.inverse
        };
        let error = revert(&mut document, &stale).unwrap_err();
        assert_eq!(error.code(), "TEXT_RUN_MISMATCH");
    }

    /// Ruling A: a vector leg must refuse when the operations it wrote are no longer there.
    ///
    /// The byte-level sibling above cannot cover this: a reflow has no operand path, so without
    /// this check an undo would splice the old `TJ` back at an index that now holds someone
    /// else's operators — restoring a stream the user never had.
    #[test]
    fn a_vector_leg_refuses_when_its_operations_changed_since() {
        let mut document = testpdf::reflow_line(false);
        let page = page_id(&document, 0).expect("page 0");
        let runs = textlocate::locate_runs(&document, page).expect("runs");
        let target = runs
            .iter()
            .find(|run| run.text.trim() == "ALPHA")
            .expect("the fixture's first run")
            .clone();
        let measure = measure_fixed(target.advance + 60.0);
        let outcome = edit(
            &mut document,
            &request(&target, "ALPHA ALPHA", target.advance, &measure),
        )
        .unwrap();

        // A later, unrelated edit landing where the reflow wrote: the recorded `new_stream` is
        // no longer what is there.
        let mut stale = outcome.inverse.clone();
        let ops = stale
            .ops
            .as_mut()
            .expect("a reflow's inverse is a vector leg");
        ops.new_stream = b"BT ET".to_vec();

        let error = revert(&mut document, &stale).unwrap_err();
        assert_eq!(error.code(), "TEXT_RUN_MISMATCH");
    }

    /// U-2: a reflow-shaped multi-operator write is **one** undo, and it survives the trip to
    /// the UI as one entry.
    ///
    /// `undo_restores_the_do_and_drops_the_clone` covers a different kind of grouped write
    /// (`Do` + clone, where the operator count never changes), so it is not evidence for this:
    /// the reflow puts **three** operations where one stood, and any undo that stepped per
    /// operator would leave the stream half-restored between steps.
    #[test]
    fn a_reflow_shaped_multi_operand_edit_is_one_undo() {
        let mut document = testpdf::reflow_line(false);
        let page = page_id(&document, 0).expect("page 0");
        let before = page_content_bytes(&document, page);
        let runs = textlocate::locate_runs(&document, page).expect("runs");
        let target = runs
            .iter()
            .find(|run| run.text.trim() == "ALPHA")
            .expect("the fixture's first run")
            .clone();
        let measure = measure_fixed(target.advance + 60.0);
        let outcome = edit(
            &mut document,
            &request(&target, "ALPHA ALPHA", target.advance, &measure),
        )
        .expect("a wider replacement that fits is a reflow");

        let after = page_content_bytes(&document, page);

        // The write inserted a `Td`: that is what makes this multi-operator rather than a byte
        // substitution, and it is why the operator count cannot be addressed by an operand path.
        let written = textlocate::read_level(&document, page, &[])
            .expect("the page has content")
            .encode()
            .expect("content encodes");
        assert!(
            written.windows(2).any(|window| window == b"Td"),
            "the reflow must insert a Td; without it this is not the shape U-2 is about"
        );

        // Exactly one entry, and it is a vector leg. A per-operator undo would need three.
        assert!(
            outcome.inverse.ops.is_some(),
            "a reflow's undo is one vector leg, not one entry per operator"
        );
        assert_eq!(
            outcome
                .inverse
                .ops
                .as_ref()
                .map(|ops| ops.new_ops_len().unwrap()),
            Some(3),
            "the write left TJ + Td + TJ at the replaced index"
        );

        // The record survives the trip the UI actually makes. `ContentOperation` is what
        // `EditorProvider.push` stores and what a later `revert` reads back, so a leg that only
        // exists in memory is not a replayable undo.
        let json = serde_json::to_string(&outcome.inverse).expect("the inverse serialises");
        let replayed: ContentOperation = serde_json::from_str(&json).expect("and deserialises");
        assert_eq!(
            replayed.ops, outcome.inverse.ops,
            "the vector leg must survive the round trip to the UI and back"
        );

        // One undo, from the round-tripped record: the exact pre-edit stream, in one step.
        revert(&mut document, &replayed).expect("the inverse replays");
        assert_eq!(
            page_content_bytes(&document, page),
            before,
            "one undo restores the pre-reflow stream — the whole TJ + Td + TJ vector at once"
        );
        assert_ne!(
            before, after,
            "and the edit had changed it in the first place"
        );
    }

    /// B-7: undo takes the clone out again. After an edit of a named `ActualText` and its
    /// revert, the `BDC` names its original entry, the clone key is gone, the clone object is
    /// gone, and the shared entry never changed.
    #[test]
    fn revert_removes_the_property_clone() {
        let mut document = testpdf::named_property_shared_actualtext();
        let run =
            textlocate::locate_runs(&document, page_id(&document, 0).unwrap()).unwrap()[0].clone();
        let measure = measure_fixed(70.0);
        let outcome = edit(&mut document, &request(&run, "OMEGA", 100.0, &measure)).unwrap();

        let clone = outcome
            .inverse
            .property_clone
            .clone()
            .expect("a named ActualText is rewritten through a clone");
        assert!(outcome.actual_text_preserved);

        revert(&mut document, &outcome.inverse).unwrap();

        let page = page_id(&document, 0).unwrap();
        let after = textlocate::decoded_content(&document, page).unwrap();
        let names: Vec<&[u8]> = after
            .operations
            .iter()
            .filter(|operation| operation.operator == "BDC")
            .filter_map(|operation| operation.operands.get(1))
            .filter_map(|operand| operand.as_name().ok())
            .collect();
        assert_eq!(
            names,
            vec![&b"P0"[..], &b"P0"[..]],
            "both BDCs name /P0 again"
        );

        {
            let properties = textlocate::properties_mut(&mut document, page).unwrap();
            assert!(
                !properties.has(&clone.new_name),
                "the clone key is removed, so the file does not accumulate orphans"
            );
            assert!(properties.has(b"P0"), "the shared entry is still there");
        }
        assert!(
            !document.objects.contains_key(&clone.clone_object),
            "the clone object itself is dropped"
        );

        // And the run still reads its original semantic text.
        let runs = textlocate::locate_runs(&document, page).unwrap();
        assert_eq!(
            runs[0].marked_content[0].actual_text.as_deref(),
            Some("ALPHA")
        );
    }

    /// P2.7.3 X1: `nested-xobject` outranks `run-mismatch`. A placeholder has no PDFium box, so
    /// the generic unpaired arm would mask the real reason — the same precedence bug H0 avoided
    /// for `rotated-text`.
    #[test]
    fn the_nested_xobject_gate_outranks_run_mismatch() {
        let document = testpdf::xobject_cycle();
        let placeholder = {
            let page = page_id(&document, 0).unwrap();
            textlocate::locate_runs(&document, page)
                .unwrap()
                .into_iter()
                .find(|run| run.operator == "Do")
                .expect("the cycle placeholder")
        };
        // No PDFium box exists for the placeholder, so the unpaired arm is in play.
        let described = describe_single(&document, 0, &placeholder, None, &[]).unwrap();
        assert_eq!(
            described.admissibility.gate.as_deref(),
            Some("nested-xobject"),
            "the traversal refusal must be the reason the user sees, not `run-mismatch`"
        );
        assert!(!described.admissibility.editable);
        assert_eq!(described.rect, None);
        assert_eq!(described.width, None);
    }

    /// A run inside a form must not merge with a run drawn directly on the page, however well
    /// their geometry abuts: one write cannot clear both, because they are in different streams.
    #[test]
    fn a_form_run_does_not_merge_with_a_page_run() {
        let head = test_run("He", 72.0, 12.0, "F1");
        let mut next = test_run("llo", 72.0 + head.advance, 12.0, "F1");
        next.id.xobject_path = vec![textlocate::XObjectStep {
            name: b"X1".to_vec(),
            op_index: 1,
        }];
        assert!(
            !mergeable(&head, &next, false, None, None),
            "different addressing levels are different runs"
        );
    }

    /// Two placeholders are never one run, even at the same origin and size: they carry no
    /// text, and merging them would invent an editable address out of two refusals.
    #[test]
    fn two_placeholders_never_merge() {
        let head = test_run("/X1", 72.0, 12.0, "");
        let next = test_run("/X1", 72.0, 12.0, "");
        let mut head = head;
        head.xobject_refusal = Some(XObjectRefusal::Cycle);
        let mut next = next;
        next.xobject_refusal = Some(XObjectRefusal::Cycle);
        assert!(!mergeable(&head, &next, false, None, None));
    }

    /// P2.7.3 X2 replaces X1's refusal: a form-addressed run is now written — but only into the
    /// **form**. The page path indexes the page stream by `op_index`, which is the *form's*
    /// offset, so writing there would land the bytes in an unrelated page operation.
    ///
    /// The page stream does change in exactly one place: the `Do` that is repointed at the
    /// clone. Every text operand on it must still be what it was.
    #[test]
    fn editing_a_form_run_writes_the_form_and_not_the_page_stream() {
        let mut document = testpdf::xobject_single();
        let page = page_id(&document, 0).unwrap();
        let form_run = textlocate::locate_runs(&document, page)
            .unwrap()
            .into_iter()
            .find(|run| run.text == "ALPHA")
            .expect("the form's run is located");
        assert_eq!(form_run.id.xobject_path.len(), 1);

        // The page's own text, before and after: the fixture has none, which is the point —
        // an `op_index` from the form must not address anything here.
        let page_text = |document: &lopdf::Document| -> Vec<Vec<u8>> {
            textlocate::decoded_content(document, page)
                .unwrap()
                .operations
                .iter()
                .filter(|operation| matches!(operation.operator.as_str(), "Tj" | "TJ" | "'" | "\""))
                .filter_map(|operation| operation.operands.first())
                .filter_map(|operand| operand.as_str().ok().map(<[u8]>::to_vec))
                .collect()
        };
        assert!(page_text(&document).is_empty());

        edit(
            &mut document,
            &request(&form_run, "BRAVO", 60.0, &measure_fixed(60.0)),
        )
        .unwrap();

        assert!(
            page_text(&document).is_empty(),
            "no text operand appears on the page: the bytes went to the form"
        );
        assert_eq!(page_draws(&document, page), vec!["X1_edit1".to_string()]);
        assert_eq!(
            form_text(&document, page, &["X1_edit1"]).as_deref(),
            Some("BRAVO")
        );
    }

    // --- P2.7.3 X2: copy-on-write per draw ------------------------------------

    /// The `Do` operands a page draws, in order, as resource names.
    fn page_draws(document: &lopdf::Document, page: lopdf::ObjectId) -> Vec<String> {
        textlocate::decoded_content(document, page)
            .unwrap()
            .operations
            .iter()
            .filter(|operation| operation.operator == "Do")
            .filter_map(|operation| operation.operands.first())
            .filter_map(|operand| operand.as_name().ok())
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .collect()
    }

    /// The text a form draws, reached by the resource names that get to it.
    fn form_text(
        document: &lopdf::Document,
        page: lopdf::ObjectId,
        path: &[&str],
    ) -> Option<String> {
        let operations = testpdf::form_operations(document, page, path)?;
        operations
            .iter()
            .find(|operation| operation.operator == "Tj")
            .and_then(|operation| operation.operands.first())
            .and_then(|operand| operand.as_str().ok())
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
    }

    /// Q2: the edit unit is the **draw**. Editing the instance the user clicked must change
    /// that instance and nothing else, so the other draw of the same form has to keep its own
    /// stream — byte for byte, not merely render the same.
    #[test]
    fn editing_one_draw_leaves_the_other_draw_byte_identical() {
        let mut document = testpdf::xobject_two_draws();
        let page = page_id(&document, 0).unwrap();

        let before: Vec<u8> = testpdf::form_stream(&document, page, &["X1"])
            .expect("the fixture draws X1")
            .decompressed_content()
            .unwrap();

        // Pick the second draw: "the other one" is then the first, and an in-place edit would
        // rewrite the stream both draws read. The second `Do` sits after the `cm`.
        let run = textlocate::locate_runs(&document, page)
            .unwrap()
            .into_iter()
            .filter(|run| run.text == "ALPHA")
            .max_by_key(|run| run.id.xobject_path[0].op_index)
            .expect("both draws are located");
        assert_eq!(run.id.xobject_path[0].op_index, 2);

        edit(
            &mut document,
            &request(&run, "BRAVO", 60.0, &measure_fixed(60.0)),
        )
        .unwrap();

        assert_eq!(
            page_draws(&document, page),
            vec!["X1".to_string(), "X1_edit1".to_string()],
            "only the clicked draw is repointed at the clone"
        );
        let after: Vec<u8> = testpdf::form_stream(&document, page, &["X1"])
            .expect("the original form is still there")
            .decompressed_content()
            .unwrap();
        assert_eq!(after, before, "the other draw's form is byte-identical");
        assert_eq!(
            form_text(&document, page, &["X1"]).as_deref(),
            Some("ALPHA")
        );
        assert_eq!(
            form_text(&document, page, &["X1_edit1"]).as_deref(),
            Some("BRAVO"),
            "the clicked draw reads the replacement"
        );
    }

    /// Q2 again, one level out: a form drawn on two pages must be copied for the page that was
    /// edited. §5.1 adds the second half — the pages share one indirect `/Resources`, so adding
    /// the clone's name must not be a write into an object the other page reads.
    #[test]
    fn editing_a_shared_form_on_one_page_leaves_the_other_page_untouched() {
        let mut document = testpdf::xobject_two_pages();
        let first = page_id(&document, 0).unwrap();
        let second = page_id(&document, 1).unwrap();

        let run = textlocate::locate_runs(&document, first)
            .unwrap()
            .into_iter()
            .find(|run| run.text == "ALPHA")
            .expect("page one's form run is located");
        edit(
            &mut document,
            &request(&run, "BRAVO", 60.0, &measure_fixed(60.0)),
        )
        .unwrap();

        assert_eq!(page_draws(&document, first), vec!["X1_edit1".to_string()]);
        assert_eq!(
            page_draws(&document, second),
            vec!["X1".to_string()],
            "page two still draws the original form"
        );
        assert_eq!(
            form_text(&document, second, &["X1"]).as_deref(),
            Some("ALPHA")
        );
        // The clone's name lives somewhere page one alone reads: page two's resources object
        // is not the one page one now names, so a rendering-neutral mutation is still a write
        // to another page's object (B-7).
        assert_ne!(
            resources_reference(&document, first),
            resources_reference(&document, second),
            "the edited page must not keep sharing its /Resources object"
        );
        assert_eq!(form_text(&document, second, &["X1_edit1"]).as_deref(), None);
    }

    /// The `/Resources` reference a page dictionary holds, as written.
    fn resources_reference(
        document: &lopdf::Document,
        page: lopdf::ObjectId,
    ) -> Option<lopdf::ObjectId> {
        document
            .get_dictionary(page)
            .ok()?
            .get(b"Resources")
            .ok()?
            .as_reference()
            .ok()
    }

    /// §2.1: a nested path is copied at **every** level, outermost first. Copying only the
    /// inner form would leave the outer one shared with the sibling draw that reached it.
    #[test]
    fn a_nested_run_is_editable_and_only_its_draw_changes() {
        let mut document = testpdf::xobject_nested();
        let page = page_id(&document, 0).unwrap();

        let run = textlocate::locate_runs(&document, page)
            .unwrap()
            .into_iter()
            .find(|run| run.text == "ALPHA")
            .expect("the nested run is located");
        assert_eq!(run.id.xobject_path.len(), 2);

        edit(
            &mut document,
            &request(&run, "BRAVO", 60.0, &measure_fixed(60.0)),
        )
        .unwrap();

        assert_eq!(page_draws(&document, page), vec!["X1_edit1".to_string()]);
        assert_eq!(
            form_text(&document, page, &["X1"]).as_deref(),
            None,
            "the original X1 draws X2, not text"
        );
        // The clone of X1 draws a clone of X2, and only that inner clone carries the edit.
        let outer =
            testpdf::form_operations(&document, page, &["X1_edit1"]).expect("the outer clone");
        let inner_names: Vec<String> = outer
            .iter()
            .filter(|operation| operation.operator == "Do")
            .filter_map(|operation| operation.operands.first())
            .filter_map(|operand| operand.as_name().ok())
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .collect();
        assert_eq!(inner_names, vec!["X2_edit1".to_string()]);
        assert_eq!(
            form_text(&document, page, &["X2"]).as_deref(),
            Some("ALPHA")
        );
        assert_eq!(
            form_text(&document, page, &["X1_edit1", "X2_edit1"]).as_deref(),
            Some("BRAVO")
        );
    }

    /// Q3: the stream is copied always, `/Resources` only when the edit touches it — here a
    /// MECH-A substitution. The substitute must land in the **clone's** private dictionary, so
    /// the shared one another form reads is unchanged.
    #[test]
    fn a_substituted_font_gets_a_private_resources_dict() {
        let mut document = testpdf::xobject_shared_resources();
        let page = page_id(&document, 0).unwrap();

        let run = textlocate::locate_runs(&document, page)
            .unwrap()
            .into_iter()
            .find(|run| run.text == "ALPHA")
            .expect("X1's run is located");
        // 84pt is the substitute's width for BRAVO at 24pt, so the gate is not what this test
        // is about; the resources dictionary is.
        edit(
            &mut document,
            &request(&run, "BRAVO", 100.0, &measure_fixed(100.0)),
        )
        .unwrap();

        // The clone declares its own /Resources, and it is not the object X2 still reads.
        let clone = testpdf::form_stream(&document, page, &["X1_edit1"]).expect("the clone");
        let clone_resources = clone
            .dict
            .get(b"Resources")
            .ok()
            .and_then(|object| object.as_reference().ok())
            .expect("the clone has a private /Resources object");
        let original = testpdf::form_stream(&document, page, &["X2"]).expect("X2");
        let original_resources = original
            .dict
            .get(b"Resources")
            .ok()
            .and_then(|object| object.as_reference().ok())
            .expect("X2 shares one /Resources object");
        assert_ne!(clone_resources, original_resources);

        let fonts = document
            .get_dictionary(clone_resources)
            .unwrap()
            .get(b"Font")
            .ok()
            .and_then(|object| object.as_dict().ok())
            .expect("the private copy keeps the form's /Font map");
        assert!(
            fonts.has(b"FS1"),
            "the substitute is installed in the clone"
        );

        let shared = document
            .get_dictionary(original_resources)
            .unwrap()
            .get(b"Font")
            .ok()
            .and_then(|object| object.as_dict().ok())
            .expect("the shared /Font map");
        assert!(
            !shared.has(b"FS1"),
            "the shared dictionary another form reads gains nothing"
        );
    }

    /// Q6: one edit is one undo, and undo leaves **no orphan**. The `Do` goes back to the
    /// original name, the clone name leaves the resources dictionary, and the clone object is
    /// gone — so edit-then-undo returns the file to what it was, not to a grown version of it.
    #[test]
    fn undo_restores_the_do_and_drops_the_clone() {
        let mut document = testpdf::xobject_single();
        let page = page_id(&document, 0).unwrap();
        let objects_before = document.objects.len();

        let run = textlocate::locate_runs(&document, page)
            .unwrap()
            .into_iter()
            .find(|run| run.text == "ALPHA")
            .expect("the form's run is located");
        let outcome = edit(
            &mut document,
            &request(&run, "BRAVO", 60.0, &measure_fixed(60.0)),
        )
        .unwrap();
        assert_eq!(page_draws(&document, page), vec!["X1_edit1".to_string()]);

        revert(&mut document, &outcome.inverse).unwrap();

        assert_eq!(
            page_draws(&document, page),
            vec!["X1".to_string()],
            "the Do names the original form again"
        );
        assert_eq!(
            form_text(&document, page, &["X1"]).as_deref(),
            Some("ALPHA")
        );
        assert_eq!(
            form_text(&document, page, &["X1_edit1"]),
            None,
            "the clone name is gone from the resources"
        );
        assert_eq!(
            document.objects.len(),
            objects_before,
            "no clone object is left behind"
        );
    }

    /// Q3, inline branch: a form that declares `/Resources` **inline** and names a sibling
    /// XObject must keep that sibling when a substitution forces a private copy.
    ///
    /// The copy used to be taken only from an indirect `/Resources`; an inline declaration fell
    /// through to an empty dictionary, so the clone's `/X2 Do` named a resource the clone no
    /// longer had. The draw still *rendered* here because the page also names `X2` and PDF
    /// resources inherit, which is exactly why a text-only assertion would stay green: the test
    /// has to look at the clone's dictionary, and at the operation that consumes the name.
    #[test]
    fn a_substitution_copies_an_inline_resources_dict_without_dropping_siblings() {
        let mut document = testpdf::xobject_subset_font();
        let page = page_id(&document, 0).unwrap();

        let run = textlocate::locate_runs(&document, page)
            .unwrap()
            .into_iter()
            .find(|run| run.text == "ALPHA")
            .expect("X1's run is located");
        let outcome = edit(
            &mut document,
            &request(&run, "BRAVO", 400.0, &measure_fixed(400.0)),
        )
        .unwrap();

        let clone = testpdf::form_stream(&document, page, &["X1_edit1"]).expect("the clone");
        let declared = clone
            .dict
            .get(b"Resources")
            .ok()
            .and_then(|object| object.as_reference().ok())
            .expect("the clone declares a private /Resources object");
        assert_eq!(
            Some(declared),
            outcome
                .inverse
                .xobject_clones
                .first()
                .and_then(|clone| clone.cloned_resources),
            "undo must drop the dictionary the edit actually created"
        );
        let resources = document.get_dictionary(declared).unwrap();

        // The font the clone uses is the substitute, installed under the clone's own name.
        let fonts = resources
            .get(b"Font")
            .ok()
            .and_then(|object| object.as_dict().ok())
            .expect("the copy keeps the /Font map");
        assert!(
            fonts.has(b"FS1"),
            "the substitute is installed in the clone"
        );

        // The sibling survives, as an entry in the copied map rather than a re-derived one.
        let xobjects = resources
            .get(b"XObject")
            .ok()
            .and_then(|object| object.as_dict().ok())
            .expect("the copy keeps the form's /XObject map");
        let x2 = xobjects
            .get(b"X2")
            .ok()
            .and_then(|object| object.as_reference().ok())
            .expect("/X2 is still named by the clone's resources");
        // The original form keeps its own inline dictionary, so the entry can be compared with
        // the one X1 still declares: the copy reuses the sibling, it does not re-create it.
        let original_x2 = testpdf::form_stream(&document, page, &["X1"])
            .and_then(|form| form.dict.get(b"Resources").ok())
            .and_then(|object| object.as_dict().ok())
            .and_then(|resources| resources.get(b"XObject").ok())
            .and_then(|object| object.as_dict().ok())
            .and_then(|xobjects| xobjects.get(b"X2").ok())
            .and_then(|object| object.as_reference().ok())
            .expect("X1's inline /XObject map names X2");
        assert_eq!(
            x2, original_x2,
            "the copied entry points at the original sibling, not a new object"
        );

        // A `Do` that names it, so the assertion is about a live reference and not a stray key.
        let clone_text = String::from_utf8_lossy(&clone.content).into_owned();
        assert!(
            clone_text.contains("/X2 Do"),
            "the clone still draws the sibling: {clone_text:?}"
        );
        let located = textlocate::locate_runs(&document, page).unwrap();
        assert_eq!(
            located
                .iter()
                .find(|run| run.text == "BRAVO")
                .expect("the sibling still resolves through the clone")
                .id
                .xobject_path
                .first()
                .map(|step| step.name.clone()),
            Some(b"X1_edit1".to_vec()),
            "BRAVO is reached through the clone, so the copied /XObject entry is the one used"
        );
    }

    /// Q3, `/Font` siblings: substituting one entry must not rewrite the rest of the map.
    ///
    /// `X1` names the subset font as `F1` and a standard-14 face as `F2`, and draws through
    /// both. Only `F1`'s run is edited; `F2` must survive **in the clone's own dictionary**,
    /// pointing at the same face, or the clone's second run names a font it no longer defines.
    #[test]
    fn a_substitution_keeps_the_other_font_entries_of_an_inline_dict() {
        let mut document = testpdf::xobject_subset_font_siblings();
        let page = page_id(&document, 0).unwrap();

        let run = textlocate::locate_runs(&document, page)
            .unwrap()
            .into_iter()
            .find(|run| run.text == "ALPHA")
            .expect("X1's F1 run is located");
        edit(
            &mut document,
            &request(&run, "BRAVO", 400.0, &measure_fixed(400.0)),
        )
        .unwrap();

        let clone = testpdf::form_stream(&document, page, &["X1_edit1"]).expect("the clone");
        let resources = clone
            .dict
            .get(b"Resources")
            .ok()
            .and_then(|object| object.as_reference().ok())
            .and_then(|id| document.get_dictionary(id).ok())
            .expect("the clone declares a private /Resources object");
        let fonts = resources
            .get(b"Font")
            .ok()
            .and_then(|object| object.as_dict().ok())
            .expect("the copy keeps the /Font map");

        assert!(fonts.has(b"FS1"), "the edited run gets the substitute");

        // `F2` is untouched: same face name, resolved through the clone's own dictionary.
        let f2 = fonts
            .get(b"F2")
            .ok()
            .and_then(|object| document.dereference(object).ok())
            .and_then(|(_, object)| object.as_dict().ok())
            .expect("the sibling font entry survives the copy");
        assert_eq!(
            f2.get(b"BaseFont")
                .ok()
                .and_then(|object| object.as_name().ok()),
            Some(b"Helvetica".as_slice()),
            "the surviving entry is the same face, not a re-derived one"
        );

        // And the run that uses it still resolves, through the clone. The page declares no
        // `/Font`, so this can only succeed through the clone's copied entry.
        let located = textlocate::locate_runs(&document, page).unwrap();
        assert_eq!(
            located
                .iter()
                .find(|run| run.text == "KEEPME")
                .expect("the F2 run is still reachable through the clone")
                .font_key,
            b"F2".to_vec()
        );
    }

    /// Q6/Q3: an undo after a **substitution** must remove the private `/Resources` too. The
    /// write path creates that dictionary lazily, so the inverse has to record what was actually
    /// made — recording nothing would leak one resources object per substitute-then-undo.
    #[test]
    fn undo_after_a_substitution_leaves_no_orphan() {
        let mut document = testpdf::xobject_shared_resources();
        let page = page_id(&document, 0).unwrap();
        let before: std::collections::HashSet<lopdf::ObjectId> =
            document.objects.keys().copied().collect();
        let run = textlocate::locate_runs(&document, page)
            .unwrap()
            .into_iter()
            .find(|run| run.text == "ALPHA")
            .expect("the form's run is located");
        let outcome = edit(
            &mut document,
            &request(&run, "BRAVO", 100.0, &measure_fixed(100.0)),
        )
        .unwrap();
        let clone = outcome
            .inverse
            .xobject_clones
            .first()
            .expect("the edit copied the draw");
        assert!(
            clone.cloned_resources.is_some(),
            "a substitution gives the clone its own /Resources"
        );
        let private = clone.cloned_resources.expect("recorded above");
        assert_ne!(
            testpdf::form_stream(&document, page, &["X1_edit1"])
                .and_then(|form| form.dict.get(b"Resources").ok())
                .and_then(|entry| entry.as_reference().ok()),
            testpdf::form_stream(&document, page, &["X1"])
                .and_then(|form| form.dict.get(b"Resources").ok())
                .and_then(|entry| entry.as_reference().ok()),
            "the clone does not keep sharing the original's dictionary"
        );

        revert(&mut document, &outcome.inverse).unwrap();

        assert!(
            !document.objects.contains_key(&private),
            "the private /Resources object is dropped on undo"
        );
        assert!(
            !document.objects.contains_key(&clone.clone_object),
            "the clone object is dropped on undo"
        );
        // The standard-14 substitute dictionary stays, exactly as it does after a page edit's
        // undo: `/FS1` is reused across a page's substitutions, so it is shared state bounded
        // at one object, not an orphan this edit created.
        let leftovers: Vec<&lopdf::ObjectId> = document
            .objects
            .keys()
            .filter(|id| !before.contains(*id))
            .collect();
        assert_eq!(
            leftovers.len(),
            1,
            "only the page's shared substitute dictionary remains: {leftovers:?}"
        );
    }

    /// Q6/Q2: the inverse is draw-scoped. Undo must restore the draw it edited and leave the
    /// other draw — which was never touched — exactly as the edit left it.
    #[test]
    fn undo_leaves_the_other_draw_untouched() {
        let mut document = testpdf::xobject_two_draws();
        let page = page_id(&document, 0).unwrap();
        let other_before = testpdf::form_stream(&document, page, &["X1"])
            .expect("the fixture draws X1")
            .decompressed_content()
            .unwrap();

        let run = textlocate::locate_runs(&document, page)
            .unwrap()
            .into_iter()
            .filter(|run| run.text == "ALPHA")
            .max_by_key(|run| run.id.xobject_path[0].op_index)
            .expect("both draws are located");
        let outcome = edit(
            &mut document,
            &request(&run, "BRAVO", 60.0, &measure_fixed(60.0)),
        )
        .unwrap();
        revert(&mut document, &outcome.inverse).unwrap();

        assert_eq!(
            page_draws(&document, page),
            vec!["X1".to_string(), "X1".to_string()],
            "both draws name the original form again"
        );
        let other_after = testpdf::form_stream(&document, page, &["X1"])
            .expect("the original form is still there")
            .decompressed_content()
            .unwrap();
        assert_eq!(other_after, other_before, "the untouched draw is unchanged");
    }

    /// The placeholder's own `Do` is not text either: even if the UI somehow sent it, the
    /// refusal names the traversal gate rather than a font or encoding failure.
    #[test]
    fn editing_a_placeholder_is_refused_with_nested_xobject() {
        let mut document = testpdf::xobject_cycle();
        let page = page_id(&document, 0).unwrap();
        let placeholder = textlocate::locate_runs(&document, page)
            .unwrap()
            .into_iter()
            .find(|run| run.operator == "Do")
            .unwrap();
        let error = edit(
            &mut document,
            &request(&placeholder, "X", 10.0, &measure_fixed(10.0)),
        )
        .expect_err("a placeholder is not text");
        assert!(
            matches!(&error, AppError::TextRunNotEditable(message) if message.contains("nested-xobject")),
            "expected a nested-xobject refusal, got {error:?}"
        );
    }

    /// P2.7.3 X1: a selection may not span two addressing levels. Two runs can sit at
    /// consecutive `op_index` values, in one style, on one baseline, running rightward — and
    /// still be in different streams, where one write could never clear both.
    #[test]
    fn a_selection_may_not_span_two_streams() {
        let head = test_run("ALPHA", 72.0, 24.0, "F1");
        let mut tail = test_run("BETA", 72.0 + head.advance, 24.0, "F1");
        tail.id.op_index = head.id.op_index + 1;
        tail.id.xobject_path = vec![textlocate::XObjectStep {
            name: b"X1".to_vec(),
            op_index: 1,
        }];

        // The same geometry in one stream does *not* refuse: the stream check is the only
        // difference between this call and the refusing one below.
        let mut one_stream = tail.clone();
        one_stream.id.xobject_path.clear();
        let one_stream_all = vec![head.clone(), one_stream.clone()];
        let one_stream_request = EditRequest {
            page: 0,
            run_id: head.id.clone(),
            expected: head.text.clone(),
            replacement: "X".into(),
            old_width: 60.0,
            font_size: 24.0,
            allow_substitution: true,
            fragments: Vec::new(),
            range: vec![FragmentRef {
                run_id: one_stream.id.clone(),
                text: one_stream.text.clone(),
            }],
            measure: &measure_fixed(60.0),
        };
        assert!(
            validate_run_range(&one_stream_all, &head, &one_stream_request).is_ok(),
            "in one stream the same selection is a legitimate range"
        );

        let all = vec![head.clone(), tail.clone()];
        let request = EditRequest {
            range: vec![FragmentRef {
                run_id: tail.id.clone(),
                text: tail.text.clone(),
            }],
            ..one_stream_request
        };
        let Err(error) = validate_run_range(&all, &head, &request) else {
            panic!("a cross-stream selection must refuse");
        };
        assert_eq!(error.code(), "TEXT_RUN_NOT_EDITABLE");
        assert!(
            format!("{error:?}").contains("selection-range"),
            "expected selection-range, got {error:?}"
        );
    }
}
