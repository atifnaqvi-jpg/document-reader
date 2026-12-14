/**
 * P3.7.3: the page and export tools are a tool-owned panel, not an always-on column.
 *
 * ## The defect this row exists for
 *
 * `EditorPane` still rendered a `Pages and export` fieldset above the viewer no matter what the
 * user was doing: the page number, rotate, delete, extract, split, flatten and both watermark
 * actions were permanently stacked over the document, and compress and decrypt lived in that
 * same always-on block. At 200% zoom the page began ~470 px down (1.6.2 hand test). A card that
 * scrolls to a permanently mounted fieldset is not a launcher -- the P3.4 class again.
 *
 * ## What this row moves
 *
 * The plan names every control that must find a new home: rotate, delete, extract, split, flatten,
 * watermark, compress, decrypt. They are one group because they all act on the document's pages,
 * not on the current selection, so they are the `pages` panel that the `Export a PDF` card (and the
 * `Compress a PDF` card, whose tool lives here) summons.
 *
 * ## Why this mounts the application and clicks
 *
 * Same reason as P3.7.1: "the panel renders the tool the user chose" is a statement about two
 * objects in the mounted shell. A source-text assertion would pass on a component this file never
 * mounts, which is exactly how the P3.4 surfaces shipped invisible. So this drives `Root`, opens a
 * document through the library row, opens the catalogue through the tab, and clicks the card.
 *
 * ## The mutations this is written against
 *
 * 1. Re-mount the `Pages and export` fieldset unconditionally in the document column → every case
 *    dies on the screen-wide absence precondition.
 * 2. Make the `Export a PDF` card a no-op (it does not summon the panel) → the "choosing export
 *    renders the panel" case dies when the fieldset never appears.
 * 3. Delete one moved control (e.g. drop the decrypt button, or the watermark input) → the
 *    capability case dies **by the control's label**, so a move that silently lost a capability
 *    fails by name rather than passing on "a panel mounted".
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
  fake.on("get_document_page_count", () => 3);
  fake.on("get_document_page_render", () => ({
    page: 0,
    width: 612,
    height: 792,
    pngBase64: "",
  }));
  fake.on("compress_availability", () => null);
  return fake;
}

/** Opens the document through the row a user actually clicks. */
async function openDocument() {
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() =>
    expect(screen.getByRole("region", { name: "Editing tools" })).toBeInTheDocument(),
  );
}

/** The panel region, by the accessible name S2.3 gave it. */
const settings = () => screen.getByRole("region", { name: "Tool settings" });

/** The catalogue grid, by the accessible name given to its `<ul>`. */
const grid = () => screen.getByRole("list", { name: "Tool catalogue" });

/**
 * The page/export fieldset, searched across the **whole document**, not just the panel.
 *
 * The row's rule is "no tool renders itself outside the host". A second, unconditional mount in
 * the document column is exactly the always-on fieldset P3.7 deletes, so this asks the whole
 * screen and the cases assert it is absent with no tool chosen and present exactly once when
 * export is.
 */
const pagesGroup = () => screen.queryByRole("group", { name: "Pages and export" });

describe("P3.7.3: the page and export tools own a panel", () => {
  it("with no tool chosen, mounts none of the page or export controls", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // The document is open -- the editing pane is on screen -- but no tool has been summoned, so
    // no page or export control may be. This is the precondition a re-mounted column kills.
    expect(screen.queryByRole("region", { name: "Editing tools" })).not.toBeNull();
    expect(pagesGroup()).toBeNull();
    // Named controls, not merely the group: a fieldset could be split and leave one button behind.
    for (const name of ["Rotate 90°", "Delete page", "Extract page", "Split here", "Export flattened"]) {
      expect(screen.queryByRole("button", { name }), name).toBeNull();
    }
    // The page number box is *not* one of the operations: it is the page indicator P3.7.5 keeps
    // persistent, so it stays on screen with no tool chosen. What may not persist is a way to
    // act on the document -- those are the controls above.
    expect(screen.getByLabelText("Page")).toBeInTheDocument();
    expect(within(settings()).getByText("Select")).toBeInTheDocument();
  });

  it("choosing Export a PDF renders every page and export control in the panel, and nothing else", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // Precondition, asserted rather than assumed: the fieldset is not on screen at all before the
    // choice. Without this the case would pass on a fieldset that was always mounted.
    expect(pagesGroup()).toBeNull();

    fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
    fireEvent.click(within(grid()).getByRole("button", { name: "Export a PDF" }));

    await waitFor(() => expect(pagesGroup()).toBeInTheDocument());

    // Exactly one: the host renders it and nothing else renders a second copy in the column.
    expect(screen.getAllByRole("group", { name: "Pages and export" })).toHaveLength(1);

    const panel = settings();
    // The mode label names the tool and the fieldset's legend names the group; both say the same
    // thing, which is the point -- the panel announces what it configures.
    expect(within(panel).getAllByText("Pages and export").length).toBeGreaterThan(0);

    // Every capability the plan names, by the label a user reads. A move that dropped one fails
    // here by name, which is the row's "do not delete a capability while moving it".
    for (const name of [
      "Rotate 90°",
      "Delete page",
      "Extract page",
      "Split here",
      "Export flattened",
      "Export with watermark",
      "Watermark a copy",
    ]) {
      expect(within(panel).getByRole("button", { name }), name).toBeInTheDocument();
    }
    // The page indicator stays persistent (P3.7.5), and the panel acts on the page it names.
    expect(screen.getByLabelText("Page")).toBeInTheDocument();
    // Watermark is an input *and* two buttons; the input shares the label.
    expect(within(panel).getByLabelText("Watermark")).toBeInTheDocument();
    // Compress moved with the group, and its trigger still lives here.
    expect(within(panel).getByRole("button", { name: /^compress…?$/i })).toBeInTheDocument();
    // Decrypt moved here too: it is a page/document write, not a persistent action.
    expect(within(panel).getByRole("button", { name: /decrypt a copy/i })).toBeInTheDocument();
    // The note that every one of these writes a sibling copy is not decoration -- it is the D2
    // promise stated before the click rather than after.
    expect(within(panel).getByText(/These write a new file/i)).toBeInTheDocument();

    // "And nothing else": the annotation style controls belong to a tool the user did not choose.
    expect(within(panel).queryByLabelText("Colour")).toBeNull();
    expect(within(panel).queryByLabelText("Opacity")).toBeNull();

    // A tool owns its panel; it does not displace the document.
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();
  });

  it("choosing Compress a PDF opens the same panel, so compress keeps its home and stays reachable", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();
    expect(pagesGroup()).toBeNull();

    fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
    fireEvent.click(within(grid()).getByRole("button", { name: "Compress a PDF" }));
    await waitFor(() => expect(pagesGroup()).toBeInTheDocument());

    // The compress trigger is in the panel, and its dialog is not open until it is pressed.
    expect(screen.queryByRole("region", { name: "Compress document" })).toBeNull();
    fireEvent.click(within(settings()).getByRole("button", { name: /^compress…?$/i }));
    expect(
      await screen.findByRole("region", { name: "Compress document" }),
    ).toBeInTheDocument();
  });
});
