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

from PIL import Image, ImageDraw, ImageFont

FONT = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"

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
    _page(lines).save(path, "PDF", resolution=144.0)


def render_mixed(path: pathlib.Path) -> None:
    """Two image-only pages in one document: page 0 English, page 1 German.

    This is the shape the user actually had — a scanned contract with pages in two languages.
    It is a separate fixture rather than a modification of the single-page ones because the
    single-page fixtures answer "does recognition work at all", while this one answers the
    harder question: does one unreadable page cost its neighbours their index?
    """
    pages = [_page(MIXED_ENGLISH), _page(MIXED_GERMAN)]
    pages[0].save(path, "PDF", resolution=144.0, save_all=True, append_images=pages[1:])


def main() -> None:
    out = pathlib.Path(__file__).resolve().parent.parent / "src-tauri/tests/fixtures"
    render(ENGLISH, out / "ocr-scan-english.pdf")
    render(GERMAN, out / "ocr-scan-german.pdf")
    render_mixed(out / "ocr-scan-mixed.pdf")


if __name__ == "__main__":
    main()
