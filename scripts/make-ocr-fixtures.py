#!/usr/bin/env python3
"""Generate the two image-only fixtures D20 needs.

Both are deliberately **image-only**: no text layer at all, which is the whole property
under test. `pdftotext` must yield nothing for either of them; if it yields anything, the
fixture stopped exercising the recognition path and the test that reads it is measuring
the text layer instead.

The words are chosen for two separate questions:

* `scan-en.pdf` is English body text that also contains the German word **Mehrarbeit**,
  because that is the word a real user searched for in a German contract and did not
  find. If the pipeline works at all, this fixture proves it — the engine is told `eng`,
  and the string is Latin script in a clean raster.
* `ocr-scan-passport.pdf` is the *failing class*: a small-format decorated colour document with a
  large tracked title, which a clean white page cannot represent.
* `ocr-scan-passport-shadow.png` is the same page under a directional shadow, where a global
  threshold finds nothing at all.
* `scan-de.pdf` is German body text around the same word. The engine is English-only
  (ruled Q3), so this fixture is the control for what a language mismatch actually does:
  it must produce *something* and the outcome must say so, not produce silence.

Rendered at 1224x1584 for a 612x792 pt page, which is 2.0x — `OCR_RENDER_SCALE`, the
scale `extract_page_for_index` renders at — so the pixel size the test sees matches the
pixel size the product sees.

Regenerate with `python3 scripts/make-ocr-fixtures.py` from the repo root. Not a build
dependency; the committed bytes are what the tests read.
"""
import pathlib
import re

from PIL import Image, ImageDraw, ImageFont

FONT = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"
FONT_BOLD = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"
FONT_MONO = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"

ENGLISH = [
    "EMPLOYMENT CONTRACT",
    "Section 4 Overtime",
    "Any additional work beyond the agreed",
    "hours is recorded as Mehrarbeit in the",
    "quarterly ledger and approved by the",
    "department head before payment.",
    "Kranichfeder documentation office.",
]

GERMAN = [
    "ARBEITSVERTRAG",
    "Paragraph 4 Ueberstunden",
    "Jede ueber die vereinbarte Arbeitszeit",
    "hinausgehende Arbeit wird als Mehrarbeit",
    "im Quartalsjournal erfasst und vor der",
    "Auszahlung von der Abteilungsleitung",
    "genehmigt.",
]


MIXED_ENGLISH = [
    "SERVICE AGREEMENT",
    "Section 2 Invoicing",
    "The supplier invoices quarterly and the",
    "buyer settles within thirty days of the",
    "invoice date. Disputes are handled in",
    "writing before the payment deadline.",
    "Kranichfeder documentation office.",
]

# The German page is the one the user's contract really contains. It must be *reported*, not
# silently dropped, and it must not prevent the English page beside it from being searchable.
MIXED_GERMAN = [
    "ARBEITSVERTRAG",
    "Paragraph 4 Ueberstunden",
    "Jede ueber die vereinbarte Arbeitszeit",
    "hinausgehende Arbeit wird als Mehrarbeit",
    "im Quartalsjournal erfasst und vor der",
    "Auszahlung von der Abteilungsleitung",
    "genehmigt.",
]


def _page(lines: list[str]) -> Image.Image:
    image = Image.new("RGB", (1224, 1584), "white")
    draw = ImageDraw.Draw(image)
    font = ImageFont.truetype(FONT, 34)
    y = 120
    for line in lines:
        draw.text((100, y), line, fill="black", font=font)
        y += 56
    return image


def render(lines: list[str], path: pathlib.Path) -> None:
    # resolution=144 makes the page 612x792 pt, so the raster is 2.0x as the OCR path is.
    save_pdf(_page(lines), path)


def render_mixed(path: pathlib.Path) -> None:
    """Two image-only pages in one document: page 0 English, page 1 German.

    This is the shape the user actually had — a scanned contract with pages in two languages.
    It is a separate fixture rather than a modification of the single-page ones because the
    single-page fixtures answer "does recognition work at all", while this one answers the
    harder question: does one unreadable page cost its neighbours their index?
    """
    pages = [_page(MIXED_ENGLISH), _page(MIXED_GERMAN)]
    # Multi-page: PIL's `save_all` path needs the same pinning, applied to the finished file.
    pages[0].save(path, "PDF", resolution=144.0, save_all=True, append_images=pages[1:])
    body = path.read_bytes()
    path.write_bytes(re.sub(rb"D:\d{14}Z", b"D:20260101000000Z", body))


# The failing class from D21: a passport data page. The two English fixtures are clean white
# pages of uniform body text, and *that is why they passed for two releases while the user's
# document did not*. A synthetic clean render cannot fail: every stage of the pipeline is being
# handed the one input the pipeline is best at.
#
# This page is modelled on what the user actually opened: a large title in widely-tracked capitals,
# a tinted background, a decorative multi-line border with corner rosettes, labelled field pairs,
# and a machine-readable zone along the bottom. It is 125x88 mm (ID-3 booklet data page) rather
# than A4, so the physical size that makes OCR_RENDER_SCALE yield small text is part of the test.
PASSPORT_PAGE_MM = (125, 88)
PASSPORT_PT = tuple(mm / 25.4 * 72 for mm in PASSPORT_PAGE_MM)

PASSPORT_FIELDS = [
    ("Surname", "MUELLER"),
    ("Given names", "ANNA MARIA"),
    ("Nationality", "GERMAN"),
    ("Date of birth", "14 MARCH 1988"),
    ("Place of birth", "HAMBURG"),
    ("Date of issue", "02 JANUARY 2021"),
    ("Date of expiry", "01 JANUARY 2031"),
    ("Authority", "CITY OF HAMBURG"),
]
PASSPORT_MRZ = [
    "P<D<<MUELLER<<ANNA<MARIA<<<<<<<<<<<<<<<<<<<<<<",
    "C01X00T47D<<MUELLER<<ANNA<MARIA<<19880314<F<3101016",
]


def _passport_page(scale: float = 2.0) -> Image.Image:
    """A passport data page at `scale` times 72 DPI."""
    width, height = (int(value * scale) for value in PASSPORT_PT)
    image = Image.new("RGB", (width, height), (214, 232, 214))
    draw = ImageDraw.Draw(image)

    # A guilloche is many fine parallel lines; six nested rectangles with rosettes is enough to
    # produce the high-frequency texture that competes with the text for segmentation.
    for inset in range(2, int(6 * scale)):
        draw.rectangle(
            [inset, inset, width - inset, height - inset], outline=(40, 90, 50)
        )
    # Corner rosettes, placed clear of the title. An earlier version centred them on the top edge
    # and drew straight through the "PA" of PASSPORT, which made the fixture's title unreadable for
    # a reason that had nothing to do with the pipeline. A fixture that fails for its own reasons
    # is worse than no fixture: it produces a confident diagnosis of the wrong thing.
    radius = int(12 * scale)
    for centre_x, centre_y in (
        (width - radius - int(8 * scale), radius + int(8 * scale)),
        (width - radius - int(8 * scale), height - radius - int(8 * scale)),
    ):
        for ring in range(5):
            offset = ring * int(2 * scale)
            draw.ellipse(
                [
                    centre_x - radius + offset,
                    centre_y - radius + offset,
                    centre_x + radius - offset,
                    centre_y + radius - offset,
                ],
                outline=(30, 110, 60),
                width=max(1, int(scale / 2)),
            )

    draw.text(
        (int(18 * scale), int(8 * scale)),
        "PASSPORT",
        font=ImageFont.truetype(FONT_BOLD, int(11 * scale)),
        fill=(20, 40, 25),
    )
    label_font = ImageFont.truetype(FONT, int(4.5 * scale))
    value_font = ImageFont.truetype(FONT_BOLD, int(5.5 * scale))
    y = int(26 * scale)
    for label, value in PASSPORT_FIELDS:
        draw.text((int(18 * scale), y), label, font=label_font, fill=(30, 55, 35))
        draw.text((int(60 * scale), y), value, font=value_font, fill=(15, 30, 20))
        y += int(8 * scale)

    mrz_font = ImageFont.truetype(FONT_MONO, int(4.6 * scale))
    draw.text(
        (int(8 * scale), height - int(15 * scale)),
        PASSPORT_MRZ[0],
        font=mrz_font,
        fill=(10, 10, 10),
    )
    draw.text(
        (int(8 * scale), height - int(8 * scale)),
        PASSPORT_MRZ[1],
        font=mrz_font,
        fill=(10, 10, 10),
    )
    return image


def save_pdf(image: Image.Image, path: pathlib.Path) -> None:
    """Writes an image-only PDF whose bytes depend only on the drawing.

    PIL stamps `/CreationDate` and `/ModDate` with the wall clock, so regenerating the fixtures
    dirtied three committed files on every run for no change in content (measured 2026-12-10: two
    runs of the same script produced different SHA-256). A fixture you cannot reproduce is a fixture
    whose provenance you cannot check, so the stamps are pinned to a fixed instant afterwards.
    """
    image.save(path, "PDF", resolution=144.0)
    body = path.read_bytes()
    pinned = re.sub(rb"D:\d{14}Z", b"D:20260101000000Z", body)
    path.write_bytes(pinned)


def render_passport(path: pathlib.Path) -> None:
    """The passport data page as an image-only PDF at the product's render scale."""
    save_pdf(_passport_page(2.0), path)


def render_shadowed_passport(path: pathlib.Path) -> None:
    """The same page under a directional shadow, as a raw PNG.

    A global threshold cannot separate ink from paper when one edge of the page is darker than the
    other, and the measured result is **zero words** -- not "some words", zero -- which the product
    then reports as a blank page. This raster is the regression: it must yield words, and under
    Otsu it yields none.
    """
    image = _passport_page(2.0).copy()
    pixels = image.load()
    for x in range(image.width):
        illumination = 0.45 + 0.55 * (x / image.width)
        for y in range(image.height):
            red, green, blue = pixels[x, y]
            pixels[x, y] = (
                int(red * illumination),
                int(green * illumination),
                int(blue * illumination),
            )
    image.save(path, "PNG")


def main() -> None:
    out = pathlib.Path(__file__).resolve().parent.parent / "src-tauri/tests/fixtures"
    render(ENGLISH, out / "ocr-scan-english.pdf")
    render(GERMAN, out / "ocr-scan-german.pdf")
    render_mixed(out / "ocr-scan-mixed.pdf")
    render_passport(out / "ocr-scan-passport.pdf")
    render_shadowed_passport(out / "ocr-scan-passport-shadow.png")


if __name__ == "__main__":
    main()
