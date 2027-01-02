/**
 * P3.7.7: "Scan and recognise text" is a tool-owned panel, not an always-on mount.
 *
 * ## The defect this row exists for
 *
 * P3.7.1–P3.7.6 moved four settings components and the text picker into the panel host, and
 * P3.7.6 pinned that the page is not displaced while no tool is chosen. But `App` still mounted
 * `OcrPanel` unconditionally in the document view for every open document: the "Scan and
 * recognise text" card declares `surface: "panel"`, so a card that promised a panel was reaching
 * a surface that was already on screen. That is the same defect P3.7 deletes — a tool rendering
 * itself outside the one host — one surface over. The phase's own premise is "no tool renders
 * itself outside the host", and this was the last such mount.
 *
 * ## What moves, and what stays automatic
 *
 * The panel's manual re-run (`index_document`) moves into the `ocr` arm of the panel host, opened
 * by its catalogue card. Automatic recognition at import is untouched: this row moves a *surface*,
 * it does not remove the import-time pass (P3.5 Q5). The panel still says text is recognised
 * automatically and offers the button only for a missing language pack or a failed run.
 *
 * ## Why this mounts the application and clicks
 *
 * Same reason as every P3.7 row: "the panel renders the tool the user chose" is a statement about
 * two objects in the mounted shell. A source-text assertion would pass on a component this file
 * never mounts, which is how the P3.4 surfaces shipped invisible. So this drives `Root`, opens a
 * document through the library row, opens the catalogue through its tab, and clicks the card.
 *
 * ## The mutations this is written against
 *
 * 1. Leave `<OcrPanel>` mounted unconditionally in the document view → the absence case dies on
 *    the screen-wide precondition (the region is on screen with no tool chosen).
 * 2. Make the "Scan and recognise text" card a no-op → the summoning case dies when the region
 *    never appears.
 * 3. Drop the `ocr` arm from the panel host → the summoning case dies at its first `waitFor`.
 * 4. Move the panel but lose its one control → case 4 fails by the button's label, so a move that
 *    silently lost the capability fails by name rather than passing on "a panel mounted".
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { installFakeBackend, type FakeBackend } from "./test/tauri";
import type { LibraryEntry } from "./api/types";

let backend: FakeBackend | null = null;

afterEach(() => {
  backend?.teardown();
  backend = null;
});

// Home lists recent document titles too, so a library click is scoped to the sidebar.
const library = () => screen.getByRole("complementary", { name: "Library" });

const pdf: LibraryEntry = {
  id: "maastricht",
  title: "Maastricht",
  author: null,
  pages: 3,
  format: "pdf",
  path: "/books/maastricht.pdf",
  missing: false,
  addedAt: 1,
  lastOpenedAt: 2,
  encrypted: false,
};

/** A mounted shell holding one document, with every read the viewer and providers make. */
function shellWithDocument(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => []);
  fake.on("list_form_fields", () => []);
  fake.on("redact_marks", () => []);
  fake.on("get_page_text_runs", () => []);
  fake.on("get_document_page_count", () => 3);
  fake.on("get_document_page_render", () => ({
    page: 0,
    width: 612,
    height: 792,
    pngBase64: "",
  }));
  fake.on("compress_availability", () => null);
  fake.on("get_index_status", () => null);
  fake.on("get_index_trace_path", () => "/tmp/index.log");
  fake.on("index_document", () => ({
    pagesIndexed: 3,
    pagesSkipped: 0,
    pagesText: 3,
    pagesRecognized: 0,
    pagesImageOnly: 0,
    cancelled: false,
  }));
  return fake;
}

/** Opens the document through the row a user actually clicks. */
async function openDocument() {
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
}

/** The panel region, by the accessible name S2.3 gave it. */
const settings = () => screen.getByRole("region", { name: "Tool settings" });

/** The catalogue grid, by the accessible name given to its `<ul>`. */
const grid = () => screen.getByRole("list", { name: "Tool catalogue" });

/** Opens the catalogue through the tab a user clicks. */
function openCatalogue() {
  fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
}

/**
 * The OCR surface, searched across the **whole document**, not just the panel.
 *
 * The row's rule is "no tool renders itself outside the host". A second, unconditional mount in
 * the document column is exactly the always-on surface P3.7 deletes, so this asks the whole
 * screen; the cases assert absence with no tool chosen and presence exactly once when `ocr` is.
 */
const ocrRegion = () => screen.queryByRole("region", { name: "Scan and recognise text" });

describe("P3.7.7: Scan and recognise text owns its panel", () => {
  it("with no tool chosen, mounts no OCR surface", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // The document and its editor are open, but no tool is summoned, so the OCR panel may not be.
    // This is the precondition an unconditional mount kills.
    expect(screen.queryByRole("region", { name: "Editing tools" })).not.toBeNull();
    expect(ocrRegion()).toBeNull();
    // By name, not merely the region: a split mount could leave its one control behind.
    expect(screen.queryByRole("button", { name: /recognise text now/i })).toBeNull();
    expect(within(settings()).getByText("Select")).toBeInTheDocument();
  });

  it("the card summons the OCR panel inside the host, and the document stays mounted", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // Precondition, asserted: the panel is not on screen at all before the choice.
    expect(ocrRegion()).toBeNull();

    openCatalogue();
    fireEvent.click(within(grid()).getByRole("button", { name: "Scan and recognise text" }));

    await waitFor(() => expect(ocrRegion()).toBeInTheDocument());

    // Exactly one, and it lives *inside* the one tool-settings band -- a launcher, not a scrollbar.
    expect(screen.getAllByRole("region", { name: "Scan and recognise text" })).toHaveLength(1);
    expect(settings().contains(ocrRegion()!)).toBe(true);

    // The one capability the panel carries, by the label a user reads. A move that dropped it
    // fails here by name.
    expect(
      within(settings()).getByRole("button", { name: /recognise text now/i }),
    ).toBeInTheDocument();

    // A tool owns its panel; it does not displace the document.
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();
  });

  it("pressing Recognise text now invokes index_document for the open document", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();
    openCatalogue();
    fireEvent.click(within(grid()).getByRole("button", { name: "Scan and recognise text" }));
    await waitFor(() => expect(ocrRegion()).toBeInTheDocument());

    expect(backend!.callsTo("index_document")).toHaveLength(0);
    fireEvent.click(within(settings()).getByRole("button", { name: /recognise text now/i }));
    await waitFor(() => expect(backend!.callsTo("index_document")).toHaveLength(1));
    expect(backend!.callsTo("index_document")[0]).toEqual({ documentId: "maastricht" });
  });

  it("one panel at a time: summoning OCR replaces an earlier tool's panel", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // Open the text picker first, then choose OCR: the host shows one tool at a time.
    openCatalogue();
    fireEvent.click(within(grid()).getByRole("button", { name: "Edit text" }));
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Edit text on this page" })).toBeInTheDocument(),
    );

    openCatalogue();
    fireEvent.click(within(grid()).getByRole("button", { name: "Scan and recognise text" }));
    await waitFor(() => expect(ocrRegion()).toBeInTheDocument());

    expect(screen.queryByRole("button", { name: "Edit text on this page" })).toBeNull();
  });
});
