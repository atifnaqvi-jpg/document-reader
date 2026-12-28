//! `/AP` appearance-stream construction for the types that need one (D-A8).
//!
//! Markup (highlight, underline, strikeout, squiggly) deliberately gets no appearance here:
//! every viewer synthesises it from `/QuadPoints`, so writing one would duplicate what the
//! viewer already does and could disagree with it. Free text is the opposite case -- there is
//! no synthesis to rely on, because nothing tells a viewer what a free-text box should look
//! like. Without `/AP` a text box is visible in Adobe and invisible everywhere else.

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Dictionary, Object, Stream};

use crate::model::FreeTextMode;

/// The resource name the free-text appearance draws with.
///
/// `Helv` is the name Acrobat's own free-text annotations use for the standard-14 font, and
/// `/DA` below names the same font, so an editor that reopens the annotation can resolve the
/// `/Tf` in `/DA` against what the appearance declares.
pub const FREE_TEXT_FONT: &str = "Helv";

/// The `/DA` string a free-text annotation carries.
///
/// `/DA` is what an editor uses when the user changes the text, so it must name a font the
/// reader can resolve without the document having embedded one. Helvetica is one of the
/// standard 14 that every conforming reader supplies; naming a font from this app's own
/// bundle would name a font a different viewer does not have, and the text would render as
/// nothing there.
pub const FREE_TEXT_DA: &str = "/Helv 12 Tf 0 g";

/// Font size used for free text.
pub const FREE_TEXT_SIZE: f32 = 12.0;

/// The `/DA` string for a free-text annotation drawn at `size`.
///
/// A typed signature is drawn at a size fitted to the box the user drew, so `/DA` has to carry
/// that size too: a viewer that re-lays-out the text from `/DA` would otherwise snap it back
/// to 12pt.
pub fn free_text_da(size: f32) -> String {
    format!("/Helv {size} Tf 0 g")
}

/// Font size for a typed signature placed in a box `width` x `height` points tall.
///
/// Hand test 2026-12-27 round 3: typed signatures were drawn at a fixed 12pt, so an extra-small
/// box cropped the name and a big box looked exactly like a medium one. The size now follows
/// the box the user drew. The height term leaves room for ascender and descender; the width
/// terms keep the name on one line, checked against both the real Helvetica metrics and the
/// wrapper's own per-character estimate so the two cannot disagree and split the name over two
/// lines of a box that only fits one.
pub fn signature_free_text_size(text: &str, width: f32, height: f32) -> f32 {
    let usable_width = (width - FREE_TEXT_INSET * 2.0).max(1.0);
    let by_height = height * 0.8;
    let chars = text.chars().count().max(1) as f32;
    let by_estimate = usable_width / (0.5 * chars);
    let by_measured = crate::editor::afm::text_width("Helvetica", text, 1.0)
        .filter(|unit| *unit > 0.0)
        .map(|unit| usable_width / unit)
        .unwrap_or(f32::INFINITY);
    by_height.min(by_estimate).min(by_measured).max(1.0)
}

/// Leading between lines, as a multiple of the font size.
const FREE_TEXT_LEADING: f32 = 1.2;

/// Left inset, so text is not flush against the box's border.
pub const FREE_TEXT_INSET: f32 = 2.0;

/// The `/IT` key a viewer reads to know which free-text flavour this is.
///
/// `/FreeText` is the default and is therefore *absent* for a text box rather than written
/// explicitly: a text box is what a viewer assumes, so an explicit value would be stating the
/// default as though it were a distinction.
pub fn it_value(mode: FreeTextMode) -> Option<&'static str> {
    match mode {
        FreeTextMode::Textbox | FreeTextMode::Callout => None,
        FreeTextMode::Typewriter => Some("FreeTextTypewriter"),
    }
}

/// Whether the mode draws a frame around its text.
///
/// Only a callout is framed (D12). Its box is the anchor for a leader line, so the box has to be
/// visible for the leader to point at something; without a frame the mark reads as a stray line
/// ending in floating text.
///
/// A **text box is text only**. This used to be `!matches!(mode, Typewriter)`, which framed the
/// text box as well, and the user saw a thin outline around their caption in the saved file
/// (D12, 1.4.0 hand-test). The typewriter was already frameless, so the previous rule only ever
/// distinguished the two modes that both should have been frameless.
pub fn is_bordered(mode: FreeTextMode) -> bool {
    matches!(mode, FreeTextMode::Callout)
}

/// Builds the `/AP /N` stream for a free-text annotation.
///
/// The stream is built in the annotation's own box space: its `/BBox` is the rect, so the
/// content draws from `(0, 0)` to the box's width and height and knows nothing about where the
/// annotation sits on the page. That is the point of an appearance stream -- the viewer
/// positions it, so a box that moves does not need its text rewritten.
///
/// Text is wrapped and then truncated at the bottom of the box rather than allowed to
/// overflow: overflowing text is drawn *outside* the annotation's rect, which puts text on the
/// page that no hit-test or comment entry accounts for.
pub fn free_text_appearance(
    text: &str,
    width: f32,
    height: f32,
    color: (f32, f32, f32),
    mode: FreeTextMode,
) -> Stream {
    free_text_appearance_sized(text, width, height, color, mode, FREE_TEXT_SIZE)
}

/// Builds the `/AP /N` stream with an explicit font size.
///
/// Ordinary text boxes keep the 12pt default; a typed signature passes the size fitted to its
/// drawn box (see [`signature_free_text_size`]) and a form-field label passes its own size.
pub fn free_text_appearance_sized(
    text: &str,
    width: f32,
    height: f32,
    color: (f32, f32, f32),
    mode: FreeTextMode,
    size: f32,
) -> Stream {
    let size = if size.is_finite() && size > 0.0 {
        size
    } else {
        FREE_TEXT_SIZE
    };
    let mut operations = vec![Operation::new("q", vec![])];

    if is_bordered(mode) {
        // The frame is drawn first so the text sits on top of it.
        operations.push(Operation::new(
            "rg",
            vec![color.0.into(), color.1.into(), color.2.into()],
        ));
        operations.push(Operation::new("w", vec![Object::Real(1.0)]));
        operations.push(Operation::new(
            "re",
            vec![
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(width),
                Object::Real(height),
            ],
        ));
        operations.push(Operation::new("S", vec![]));
    }

    operations.push(Operation::new("BT", vec![]));
    operations.push(Operation::new(
        "Tf",
        vec![
            Object::Name(FREE_TEXT_FONT.as_bytes().to_vec()),
            size.into(),
        ],
    ));
    operations.push(Operation::new(
        "rg",
        vec![color.0.into(), color.1.into(), color.2.into()],
    ));

    // An appearance stream's origin is the box's lower-left, so text starts near the top and
    // steps down. `Td` is relative to the current text position, hence the growing offset.
    let usable_width = (width - FREE_TEXT_INSET * 2.0).max(1.0);
    // Clamped to the box height so the first line is always inside it. Starting at the full
    // font size put every baseline past the bottom edge of a box shorter than one line, and
    // the stream came out empty: an annotation listed in the comment pane and invisible on
    // the page, which is the worst of both. The `/BBox` clips the descender.
    let mut baseline_from_top = size.min(height);
    let mut placed = 0.0_f32;

    for line in wrap_to_width(text, usable_width, size) {
        if baseline_from_top > height {
            break;
        }
        let y = height - baseline_from_top;
        operations.push(Operation::new(
            "Td",
            vec![
                Object::Real(if placed == 0.0 { FREE_TEXT_INSET } else { 0.0 }),
                Object::Real(y - placed),
            ],
        ));
        placed = y;
        operations.push(Operation::new(
            "Tj",
            vec![Object::String(
                escape_text(&line).into_bytes(),
                lopdf::StringFormat::Literal,
            )],
        ));
        baseline_from_top += size * FREE_TEXT_LEADING;
    }

    operations.push(Operation::new("ET", vec![]));
    operations.push(Operation::new("Q", vec![]));

    let content = Content { operations };
    let mut stream = Stream::new(Dictionary::new(), content.encode().unwrap_or_default());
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
    stream.dict.set(
        "Resources",
        dictionary! {
            "Font" => dictionary! {
                FREE_TEXT_FONT => free_text_font(),
            },
        },
    );
    stream
}

/// Line width for an ink stroke, in points.
///
/// A stroke with no width operator takes the viewer's default, which varies; a fixed width is
/// what makes the saved mark look like the one that was drawn.
pub const INK_STROKE_WIDTH: f32 = 2.0;

/// Builds the `/AP /N` stream for an ink annotation (D-A8).
///
/// `/InkList` records where the pen went but not what the stroke looks like: no width, no
/// caps, no joins. Adobe reads `/InkList` directly, so ink survives there without an
/// appearance; every other viewer draws only `/AP`, so without this the stroke is invisible.
///
/// The stream is built in the annotation's own box space, with the box's lower-left at the
/// origin. That is why the points are translated by the box's corner rather than written in
/// page coordinates: a `/BBox` starting at the origin and content in page space would put the
/// stroke off the appearance, and the viewer -- which positions the appearance at `/Rect` --
/// would draw it twice-displaced.
pub fn ink_appearance(
    strokes: &[Vec<(f32, f32)>],
    origin_x: f32,
    origin_y: f32,
    width: f32,
    height: f32,
    color: (f32, f32, f32),
) -> Stream {
    let mut operations = vec![
        Operation::new("q", vec![]),
        Operation::new("RG", vec![color.0.into(), color.1.into(), color.2.into()]),
        Operation::new("w", vec![Object::Real(INK_STROKE_WIDTH)]),
        // Round caps and joins: a freehand stroke is a pen, and a butt cap makes a turning
        // point look notched. The graphics state needs the caps set after `w` to apply.
        Operation::new("J", vec![Object::Integer(1)]),
        Operation::new("j", vec![Object::Integer(1)]),
    ];

    // Points are drawn relative to the annotation box's own lower-left (passed in, not
    // re-derived from the points): a dot's box is expanded around it, and deriving the origin
    // from the stroke would park the dot on the box corner where the `/BBox` clips half of it.
    for stroke in strokes {
        // A tap has one point and a drag can repeat a point; collapse repeats so a zero-length
        // stroke is recognised as a dot rather than drawn as a moveto that inks nothing.
        let mut points: Vec<(f32, f32)> = Vec::new();
        for point in stroke {
            if points.last() != Some(point) {
                points.push(*point);
            }
        }
        if points.is_empty() {
            continue;
        }
        if points.len() == 1 {
            // A dot: round caps turn this hairline segment into a 2pt circle. A zero-length
            // subpath is permitted to paint nothing by some viewers, so the segment is given a
            // tiny length; the round cap makes the visible mark a dot either way.
            let (x, y) = points[0];
            let bx = x - origin_x;
            let by = y - origin_y;
            operations.push(Operation::new(
                "m",
                vec![Object::Real(bx), Object::Real(by)],
            ));
            operations.push(Operation::new(
                "l",
                vec![Object::Real(bx + 0.01), Object::Real(by)],
            ));
            operations.push(Operation::new("S", vec![]));
            continue;
        }
        let mut iter = points.iter();
        if let Some((x, y)) = iter.next() {
            operations.push(Operation::new(
                "m",
                vec![Object::Real(x - origin_x), Object::Real(y - origin_y)],
            ));
        }
        for (x, y) in iter {
            operations.push(Operation::new(
                "l",
                vec![Object::Real(x - origin_x), Object::Real(y - origin_y)],
            ));
        }
        operations.push(Operation::new("S", vec![]));
    }

    operations.push(Operation::new("Q", vec![]));

    let content = Content { operations };
    let mut stream = Stream::new(Dictionary::new(), content.encode().unwrap_or_default());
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
    // No `/Resources` entry: ink draws no text and names no font. An empty resources dict is
    // correct here, and it is also why ink does not have free text's `/DR` obligation.
    stream.dict.set("Resources", Dictionary::new());
    stream
}

/// Line width for a line/arrow stroke, in points.
pub const LINE_STROKE_WIDTH: f32 = 2.0;

/// Length of each barb of an arrowhead, and the half-angle it opens to.
///
/// Fixed lengths rather than a fraction of the stroke: an arrowhead scales with the line it
/// terminates in Acrobat, but a head that grows with the line on a long leader ends up larger
/// than the text it points at.
const ARROW_HEAD_LENGTH: f32 = 10.0;
const ARROW_HEAD_HALF_WIDTH: f32 = 4.0;

/// Builds the `/AP /N` stream for a line or arrow (D-A8).
///
/// The stream is in the annotation's box space: the box's lower-left goes to the origin, so
/// the endpoints are written relative to it. Like ink, a line has no `/AP`-exempt synthesis
/// path -- `/L` gives a viewer the endpoints but not the stroke's appearance -- so without
/// this the mark is Adobe-only.
///
/// The arrowhead is drawn here *as well as* declared in `/LE`. `/LE` is the semantic record,
/// which a viewer that renders lines itself uses to draw its own head; the appearance is what
/// a viewer that only blits `/AP` shows. Writing only `/LE` leaves those viewers a plain line.
pub fn line_appearance(
    from: (f32, f32),
    to: (f32, f32),
    width: f32,
    height: f32,
    color: (f32, f32, f32),
    arrow: bool,
) -> Stream {
    let origin_x = from.0.min(to.0);
    let origin_y = from.1.min(to.1);
    let start = (from.0 - origin_x, from.1 - origin_y);
    let end = (to.0 - origin_x, to.1 - origin_y);

    let mut operations = vec![
        Operation::new("q", vec![]),
        Operation::new("RG", vec![color.0.into(), color.1.into(), color.2.into()]),
        Operation::new("w", vec![Object::Real(LINE_STROKE_WIDTH)]),
        Operation::new("J", vec![Object::Integer(1)]),
        Operation::new("m", vec![Object::Real(start.0), Object::Real(start.1)]),
        Operation::new("l", vec![Object::Real(end.0), Object::Real(end.1)]),
        Operation::new("S", vec![]),
    ];

    if arrow {
        // The head points along the line, so the barbs are the two ends of a segment centred
        // on the tip and perpendicular to the line's direction.
        let dx = end.0 - start.0;
        let dy = end.1 - start.1;
        let length = (dx * dx + dy * dy).sqrt().max(f32::EPSILON);
        let (ux, uy) = (dx / length, dy / length);

        let base_x = end.0 - ux * ARROW_HEAD_LENGTH;
        let base_y = end.1 - uy * ARROW_HEAD_LENGTH;
        // Perpendicular to the direction, scaled to the head's half-width.
        let (px, py) = (-uy * ARROW_HEAD_HALF_WIDTH, ux * ARROW_HEAD_HALF_WIDTH);

        operations.push(Operation::new(
            "rg",
            vec![color.0.into(), color.1.into(), color.2.into()],
        ));
        operations.push(Operation::new(
            "m",
            vec![Object::Real(end.0), Object::Real(end.1)],
        ));
        operations.push(Operation::new(
            "l",
            vec![Object::Real(base_x + px), Object::Real(base_y + py)],
        ));
        operations.push(Operation::new(
            "l",
            vec![Object::Real(base_x - px), Object::Real(base_y - py)],
        ));
        operations.push(Operation::new("f", vec![]));
    }

    operations.push(Operation::new("Q", vec![]));

    let content = Content { operations };
    let mut stream = Stream::new(Dictionary::new(), content.encode().unwrap_or_default());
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
    stream.dict.set("Resources", Dictionary::new());
    stream
}

/// The Bezier constant for approximating a quarter circle.
///
/// `4/3 * (sqrt(2) - 1)`. A circle cannot be drawn with straight segments or a single curve,
/// so a PDF ellipse is four cubic Beziers whose control points are offset from each quadrant
/// point by this fraction of the radius. It is the standard construction and the value every
/// PDF producer uses, so our ellipse matches what a viewer would compute for `/Circle`.
const KAPPA: f32 = 0.552_284_8;

/// Builds the `/AP /N` stream for an oval (D-A8).
///
/// The oval is `/Subtype /Circle` with the circle **inscribed in** `/Rect` (ISO 32000-1
/// 12.5.6.8), so a non-square rect yields an ellipse. That is the spec's behaviour and not an
/// approximation on our side: the rect is the bounding box the curve is drawn to fill.
pub fn oval_appearance(width: f32, height: f32, color: (f32, f32, f32)) -> Stream {
    // Radii, and the box's centre, which is where the four curves meet.
    let (rx, ry) = (width / 2.0, height / 2.0);
    let (cx, cy) = (rx, ry);
    let (ox, oy) = (rx * KAPPA, ry * KAPPA);

    let mut operations = vec![
        Operation::new("q", vec![]),
        Operation::new("RG", vec![color.0.into(), color.1.into(), color.2.into()]),
        Operation::new("w", vec![Object::Real(1.0)]),
        // Start at the right-hand quadrant point and go counter-clockwise. Each segment is
        // one quadrant: two control points on the tangent, one on the next quadrant point.
        Operation::new("m", vec![Object::Real(cx + rx), Object::Real(cy)]),
        // Right -> top.
        Operation::new(
            "c",
            vec![
                Object::Real(cx + rx),
                Object::Real(cy + oy),
                Object::Real(cx + ox),
                Object::Real(cy + ry),
                Object::Real(cx),
                Object::Real(cy + ry),
            ],
        ),
        // Top -> left.
        Operation::new(
            "c",
            vec![
                Object::Real(cx - ox),
                Object::Real(cy + ry),
                Object::Real(cx - rx),
                Object::Real(cy + oy),
                Object::Real(cx - rx),
                Object::Real(cy),
            ],
        ),
        // Left -> bottom.
        Operation::new(
            "c",
            vec![
                Object::Real(cx - rx),
                Object::Real(cy - oy),
                Object::Real(cx - ox),
                Object::Real(cy - ry),
                Object::Real(cx),
                Object::Real(cy - ry),
            ],
        ),
        // Bottom -> right, closing the curve.
        Operation::new(
            "c",
            vec![
                Object::Real(cx + ox),
                Object::Real(cy - ry),
                Object::Real(cx + rx),
                Object::Real(cy - oy),
                Object::Real(cx + rx),
                Object::Real(cy),
            ],
        ),
        Operation::new("S", vec![]),
        Operation::new("Q", vec![]),
    ];
    operations.shrink_to_fit();

    let content = Content { operations };
    let mut stream = Stream::new(Dictionary::new(), content.encode().unwrap_or_default());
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
    stream.dict.set("Resources", Dictionary::new());
    stream
}

/// The `/Font` object a free-text appearance's `/Resources` names.
///
/// Helvetica rather than a bundled font: an appearance stream naming a font the reader does
/// not have renders as nothing, and Helvetica is one of the standard 14 every conforming
/// reader supplies.
pub fn free_text_font() -> Dictionary {
    dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    }
}

/// Greedy wrap at spaces, honouring the line breaks the user typed. A word longer than the
/// box is kept whole rather than cut: truncating mid-word would put a partial word on the
/// page that the stored text does not contain.
///
/// The typed breaks matter as much as the wrapping. Splitting the whole string on whitespace
/// collapses `\n` into a space, so three lines typed with Enter came back as two re-flowed
/// ones: the text moved up the box and the tail fell off the bottom, which is what "the text
/// sits misaligned and is hidden" looks like on screen. A free-text box is a text area, and a
/// text area keeps its hard breaks.
fn wrap_to_width(text: &str, width: f32, size: f32) -> Vec<String> {
    // Measured with the same Helvetica metrics the writer already ships (`afm`), not a
    // `chars x 0.5em` estimate. The estimate wrapped text that actually fitted: the field
    // label "Name of the people:" split after "the" even though the box was measured wide
    // enough for the whole name (hand test 2026-12-27 round 4). Non-WinAnsi fallback keeps
    // the old estimate for characters AFM cannot measure.
    let measure = |candidate: &str| -> f32 {
        crate::editor::afm::text_width("Helvetica", candidate, size)
            .unwrap_or(candidate.chars().count() as f32 * size * 0.5)
    };

    let mut lines = Vec::new();
    // A textarea usually ends with the newline the user pressed last. Keeping it would burn a
    // row of a tight box on nothing, so one trailing break is dropped; interior ones stay.
    let text = text.strip_suffix('\n').unwrap_or(text);
    for paragraph in text.split('\n') {
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            if current.is_empty() {
                current.push_str(word);
            } else {
                let candidate = format!("{current} {word}");
                if width > 0.0 && measure(&candidate) <= width {
                    current = candidate;
                } else {
                    lines.push(std::mem::take(&mut current));
                    current.push_str(word);
                }
            }
        }
        // Pushed even when empty: a blank line the user typed has to occupy a row, or every
        // line after it slides up the box.
        lines.push(current);
    }
    lines
}

/// Escapes a PDF literal string. Duplicated from `export`'s helper deliberately: that one is
/// private to the export path, and sharing it would couple the appearance module to the
/// flattening code's internals.
fn escape_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '(' => escaped.push_str("\\("),
            ')' => escaped.push_str("\\)"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            _ => escaped.push(character),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_textbox_writes_no_it_key() {
        // A text box is the viewer's default, so writing `/IT /FreeText` explicitly would be
        // asserting the default. The absence is the assertion.
        assert_eq!(it_value(FreeTextMode::Textbox), None);
    }

    #[test]
    fn a_typewriter_writes_the_typewriter_it_key() {
        assert_eq!(
            it_value(FreeTextMode::Typewriter),
            Some("FreeTextTypewriter")
        );
    }

    #[test]
    fn a_callout_is_free_text_not_its_own_it_value() {
        // A callout is distinguished by its leader line (`/CL`), not by `/IT`.
        assert_eq!(it_value(FreeTextMode::Callout), None);
    }

    #[test]
    fn only_the_callout_has_a_frame() {
        // D12: the text box is text only. This assertion used to demand a frame for the
        // text box, which is why the defect shipped with a green suite -- the test encoded
        // the wrong requirement rather than merely failing to cover it.
        assert!(!is_bordered(FreeTextMode::Textbox));
        assert!(!is_bordered(FreeTextMode::Typewriter));
        assert!(is_bordered(FreeTextMode::Callout));
    }

    #[test]
    fn wrapping_never_exceeds_the_box_width() {
        let lines = wrap_to_width("the quick brown fox jumps over the lazy dog", 120.0, 12.0);
        assert!(lines.len() > 1, "a long sentence must wrap");
        for line in &lines {
            // Measured with the face the appearance declares, not a character count: the
            // count was a proxy that broke on the label wrapping (round 4).
            let measured = crate::editor::afm::text_width("Helvetica", line, 12.0)
                .expect("Helvetica measures the sample words");
            assert!(
                measured <= 120.0 + 0.001,
                "line {line:?} is {measured}pt wide, over the 120pt box"
            );
        }
    }

    #[test]
    fn a_field_label_that_fits_is_not_wrapped_by_a_char_estimate() {
        // Hand test 2026-12-27 round 4: "Name of the people:" rendered as "Name of the"
        // because the 0.5em/char estimate said the 19-character label overran the box the
        // measured width had sized for it.
        let label = "Name of the people:";
        let measured = crate::editor::afm::text_width("Helvetica", label, 10.0).unwrap();
        assert_eq!(
            wrap_to_width(label, measured + 4.0, 10.0),
            vec![label.to_string()]
        );
    }

    #[test]
    fn wrapping_keeps_a_long_word_whole() {
        let lines = wrap_to_width("supercalifragilisticexpialidocious", 40.0, 12.0);
        assert_eq!(lines, vec!["supercalifragilisticexpialidocious"]);
    }

    #[test]
    fn an_empty_string_still_yields_one_line() {
        // A stream with no `Tj` at all is valid but pointless; one empty line keeps the
        // operation sequence uniform, which the truncation rule below relies on.
        assert_eq!(wrap_to_width("", 100.0, 12.0), vec![String::new()]);
    }

    #[test]
    fn the_appearance_bbox_is_the_box_and_the_resources_name_a_font() {
        let stream =
            free_text_appearance("hello", 200.0, 60.0, (0.0, 0.0, 0.0), FreeTextMode::Textbox);
        assert_eq!(
            stream
                .dict
                .get(b"Subtype")
                .and_then(Object::as_name)
                .unwrap(),
            b"Form"
        );
        let bbox = stream.dict.get(b"BBox").and_then(Object::as_array).unwrap();
        assert_eq!(bbox.len(), 4);
        // The box origin is 0,0 by definition: the viewer positions the form.
        assert_eq!(bbox[0].as_float().unwrap(), 0.0);
        assert_eq!(bbox[1].as_float().unwrap(), 0.0);
        assert_eq!(bbox[2].as_float().unwrap(), 200.0);
        assert_eq!(bbox[3].as_float().unwrap(), 60.0);

        let resources = stream.dict.get(b"Resources").unwrap().as_dict().unwrap();
        let fonts = resources.get(b"Font").unwrap().as_dict().unwrap();
        assert!(
            fonts.get(FREE_TEXT_FONT.as_bytes()).is_ok(),
            "the appearance must declare the font it draws with, or `Tf` names nothing"
        );
    }

    #[test]
    fn typed_line_breaks_are_kept_as_separate_lines() {
        // The reported 1.1.0 defect: three lines typed with Enter came back as two re-flowed
        // ones, because the wrap split the whole string on whitespace and `\n` became a space.
        // The `/Contents` kept the newlines, so the pane and the page disagreed about how many
        // lines the annotation had, and the text moved up the box.
        let lines = wrap_to_width("alpha\nbeta\ngamma", 196.0, 12.0);
        assert_eq!(lines, vec!["alpha", "beta", "gamma"]);
    }

    #[test]
    fn a_typed_blank_line_occupies_a_row() {
        // Without this the line after a blank one slides up into its place.
        let lines = wrap_to_width("alpha\n\nbeta", 196.0, 12.0);
        assert_eq!(lines, vec!["alpha", "", "beta"]);
    }

    #[test]
    fn one_trailing_newline_does_not_burn_a_row() {
        // A textarea almost always ends with the final Enter. Keeping that empty paragraph
        // would push a tight box's last real line out of view for nothing.
        assert_eq!(
            wrap_to_width("alpha\nbeta\n", 196.0, 12.0),
            vec!["alpha", "beta"]
        );
        // An interior blank line is still a row: only the trailing one is dropped.
        assert_eq!(
            wrap_to_width("alpha\n\nbeta\n", 196.0, 12.0),
            vec!["alpha", "", "beta"]
        );
    }

    #[test]
    fn a_single_typed_line_is_unchanged_by_the_break_handling() {
        assert_eq!(wrap_to_width("one line", 196.0, 12.0), vec!["one line"]);
    }

    #[test]
    fn text_is_truncated_rather_than_overflowing_the_box() {
        // Overflowing text is drawn outside the annotation's rect, which puts text on the
        // page that no hit-test or comment entry accounts for.
        let long = "word ".repeat(200);
        let stream =
            free_text_appearance(&long, 100.0, 40.0, (0.0, 0.0, 0.0), FreeTextMode::Textbox);
        let content = String::from_utf8_lossy(stream.content.as_slice());
        let drawn = content.matches("Tj").count();
        // 40pt of box at 12pt and 1.2 leading fits three baselines; the fourth is past the
        // bottom edge and must not be emitted.
        assert!(
            drawn <= 3,
            "drew {drawn} lines into a box that fits at most 3"
        );
    }

    #[test]
    fn parentheses_in_the_text_are_escaped() {
        // An unescaped `)` closes the literal string early and the rest of the text becomes
        // content-stream operators. The appearance-stream version of the bug `export` guards.
        assert_eq!(escape_text("a(b)c"), "a\\(b\\)c");
    }

    #[test]
    fn a_single_point_ink_stroke_is_drawn_as_a_dot() {
        // Hand test 2026-12-27 round 3: a tap (the dot of a small "i") was dropped. The
        // appearance must stroke a tiny round-capped segment centred in the expanded box.
        let stream = ink_appearance(
            &[vec![(100.0, 500.0)]],
            98.5,
            498.5,
            3.0,
            3.0,
            (0.0, 0.0, 0.0),
        );
        let content = Content::decode(&stream.content).unwrap();
        let operators: Vec<&str> = content
            .operations
            .iter()
            .map(|operation| operation.operator.as_str())
            .collect();
        assert!(operators.contains(&"m"), "a dot needs a moveto");
        assert!(
            operators.contains(&"l"),
            "a round-capped dot needs a segment"
        );
        assert!(operators.contains(&"S"), "the dot must be stroked");
        let moveto = content
            .operations
            .iter()
            .find(|operation| operation.operator == "m")
            .unwrap();
        let x = moveto.operands[0].as_float().unwrap();
        let y = moveto.operands[1].as_float().unwrap();
        assert!(
            (x - 1.5).abs() < 0.001 && (y - 1.5).abs() < 0.001,
            "the dot must sit in the middle of its box, got ({x}, {y})"
        );
    }

    #[test]
    fn a_typed_signature_font_size_scales_with_the_drawn_box() {
        // Hand test 2026-12-27 round 3: medium and big boxes drew the same size.
        let small = signature_free_text_size("Atif", 200.0, 20.0);
        let medium = signature_free_text_size("Atif", 200.0, 40.0);
        let big = signature_free_text_size("Atif", 200.0, 80.0);
        assert!(small < medium && medium < big, "{small} {medium} {big}");
        assert!((small - 16.0).abs() < 0.001, "small {small}");
        assert!((medium - 32.0).abs() < 0.001, "medium {medium}");
        assert!((big - 64.0).abs() < 0.001, "big {big}");
    }

    #[test]
    fn a_typed_signature_font_size_is_capped_by_a_narrow_box() {
        // A tall narrow box cannot take the height-derived size: the name would be clipped.
        let wide = signature_free_text_size("Atif Nachname", 300.0, 40.0);
        let narrow = signature_free_text_size("Atif Nachname", 60.0, 40.0);
        assert!(
            narrow < wide,
            "a narrow box must shrink the text: {narrow} vs {wide}"
        );
        let unit = crate::editor::afm::text_width("Helvetica", "Atif Nachname", 1.0).unwrap();
        let usable = 60.0 - 2.0 * FREE_TEXT_INSET;
        assert!(
            narrow * unit <= usable + 0.01,
            "the fitted text still exceeds the box width"
        );
    }

    #[test]
    fn a_free_text_appearance_uses_the_size_it_is_given() {
        let stream = free_text_appearance_sized(
            "Atif",
            200.0,
            40.0,
            (0.0, 0.0, 0.0),
            FreeTextMode::Textbox,
            32.0,
        );
        let content = Content::decode(&stream.content).unwrap();
        let tf = content
            .operations
            .iter()
            .find(|operation| operation.operator == "Tf")
            .unwrap();
        assert_eq!(tf.operands[1].as_float().unwrap(), 32.0);
    }
}
