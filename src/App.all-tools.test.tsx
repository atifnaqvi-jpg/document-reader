/**
 * P3.6 S4.1: the All tools catalogue (design §3).
 *
 * ## What the ruling asks for
 *
 * The All tools surface is the catalogue of everything the product can do: a **flat grid**, a
 * **search field above it**, and **no gating badges** — nothing is withheld in DocuPro, so there is
 * nothing to lock, upsell or mark `Pro`. The acceptance is that **every shipped feature of design
 * §9.1 appears**. §9.1 is the list of features that exist, are hand-tested, and were unplaced in
 * the old panel stack; the catalogue is the surface that names them.
 *
 * ## Why it mounts the application
 *
 * The P3.4 defect class is a surface that passes its own tests and is imported by nothing. A
 * catalogue that lists §9.1 in a module but never renders it in the shell would look finished and
 * be invisible, so this drives `Root`, opens the `All tools` tab, and reads the accessibility tree.
 *
 * ## What it deliberately does not claim
 *
 * That each card opens *its own* surface. That is S4.2's reachability guard, and asserting it here
 * would make this a weaker copy of a stronger test. What S4.1 wires is one real effect — choosing a
 * card reveals the document whose tools the card names, by closing the browser — and the last case
 * below pins exactly that, so the cards are not dead buttons.
 *
 * ## The mutations these are written against
 *
 * 1. Drop a §9.1 feature from `CATALOGUE` → the coverage case dies naming the missing id.
 * 2. Group the grid under headings (a nested list) → the flat-grid case dies.
 * 3. Stop filtering on the search box → the filter case dies.
 * 4. Put the search field below the grid → the "above" case dies.
 * 5. Render a lock/premium badge → the no-gating case dies.
 * 6. Make the card a no-op → the "choosing a card reveals the document" case dies.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { CATALOGUE } from "./components/toolCatalogue";
import { installFakeBackend, type FakeBackend } from "./test/tauri";
import type { LibraryEntry } from "./api/types";

let backend: FakeBackend | null = null;

// Home lists recent document titles too, so a library click is scoped to the sidebar.
const library = () => screen.getByRole("complementary", { name: "Library" });

afterEach(() => {
  backend?.teardown();
  backend = null;
});

const pdf = (id: string, title: string): LibraryEntry => ({
  id,
  title,
  author: null,
  pages: 3,
  format: "pdf",
  path: `/books/${id}.pdf`,
  missing: false,
  addedAt: 1,
  lastOpenedAt: 2,
  encrypted: false,
});

/** A mounted shell holding one document, with every read the viewer and providers make. */
function shellWithDocument(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf("maastricht", "Maastricht")]);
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

/** The catalogue's grid, by the accessible name given to the `<ul>`. */
const grid = () => screen.getByRole("list", { name: "Tool catalogue" });

/** The search field that filters the grid, scoped inside the panel (the app has its own). */
const catalogueSearch = () =>
  within(screen.getByRole("complementary", { name: "All tools panel" })).getByRole(
    "searchbox",
    { name: "Search tools" },
  );

/** Every card label currently shown in the grid, in order. */
const cardLabels = () =>
  within(grid())
    .getAllByRole("listitem")
    .map((item) => within(item).getByRole("button").textContent?.trim() ?? "");

/** Opens the catalogue through the tab a user clicks. */
function openCatalogue() {
  fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
}

describe("P3.6 S4.1: the All tools catalogue", () => {
  it("lists every shipped feature of design §9.1, in a mounted application", async () => {
    // The ids §9.1 names, written out rather than derived from the module: a feature quietly
    // deleted from CATALOGUE must fail here, and reading the same list twice would not notice.
    const expected = [
      "annotations",
      "textedit",
      "fillsign",
      "forms",
      "prepare-form",
      "fdf",
      "protect",
      "redact",
      "certificate",
      "organize",
      "compress",
      "ocr",
      "accessibility",
      "compare",
      "export",
      "search",
      "zoom",
    ];
    expect(CATALOGUE.map((entry) => entry.id).sort()).toEqual([...expected].sort());

    backend = shellWithDocument();
    render(<Root />);
    openCatalogue();

    // Every catalogue entry is rendered as a card in the grid, by its label.
    const labels = cardLabels();
    expect(labels).toHaveLength(CATALOGUE.length);
    for (const entry of CATALOGUE) {
      expect(labels, `missing catalogue card for "${entry.label}"`).toContain(entry.label);
    }
  });

  it("is a flat grid: every card is one level deep, with no group headings between", async () => {
    backend = shellWithDocument();
    render(<Root />);
    openCatalogue();

    const list = grid();
    // Flat means: every entry is a direct child of the one list -- no nested lists, no headings
    // dividing the grid into sections.
    const items = within(list).getAllByRole("listitem");
    for (const item of items) {
      expect(item.parentElement).toBe(list);
      expect(within(item).queryByRole("list")).toBeNull();
    }
    // The grid names no group. A heading inside the catalogue is the nesting this case forbids.
    expect(within(list).queryAllByRole("heading")).toEqual([]);
  });

  it("filters the grid from the search field above it", async () => {
    backend = shellWithDocument();
    render(<Root />);
    openCatalogue();

    const search = catalogueSearch();
    // "Above" is DOM order, not pixels jsdom cannot see: the field precedes the grid in the panel.
    expect(
      search.compareDocumentPosition(grid()) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();

    fireEvent.change(search, { target: { value: "compress" } });

    const labels = cardLabels();
    expect(labels).toEqual(["Compress a PDF"]);

    // A query that matches nothing says so rather than showing an empty grid with no explanation.
    fireEvent.change(search, { target: { value: "zzzz" } });
    expect(screen.queryByRole("list", { name: "Tool catalogue" })).toBeNull();
    expect(screen.getByText("No tools match your search.")).toBeInTheDocument();

    // Clearing restores the whole catalogue: filtering is a view, not a removal.
    fireEvent.change(search, { target: { value: "" } });
    expect(cardLabels()).toHaveLength(CATALOGUE.length);
  });

  it("withholds nothing: no gating badge, and every card is usable with a document open", async () => {
    backend = shellWithDocument();
    render(<Root />);
    fireEvent.click(await within(library()).findByText("Maastricht"));
    await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
    openCatalogue();

    const list = grid();
    // Nothing is locked: no card carries a lock/upsell marker, and none is disabled.
    expect(list.textContent ?? "").not.toMatch(/locked|premium|upgrade|subscribe|trial/i);
    for (const item of within(list).getAllByRole("listitem")) {
      const button = within(item).getByRole("button");
      expect(button).toBeEnabled();
    }
  });

  it("choosing a card reveals the document whose tools the card names", async () => {
    backend = shellWithDocument();
    render(<Root />);
    fireEvent.click(await within(library()).findByText("Maastricht"));
    await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
    openCatalogue();
    expect(screen.getByRole("complementary", { name: "All tools panel" })).toBeInTheDocument();

    fireEvent.click(within(grid()).getByRole("button", { name: /compress a pdf/i }));

    // Browsing takes you to the document the tool acts on, and the browser closes behind you. The
    // card is not a no-op: the panel this click dismissed is gone, and the document is still there.
    expect(screen.queryByRole("complementary", { name: "All tools panel" })).toBeNull();
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Editing tools" })).toBeInTheDocument();
  });

  it("disables a document-scoped card with a stated reason when no document is open", async () => {
    backend = shellWithDocument();
    render(<Root />);
    // Home is showing; the panel can still be opened, and the catalogue is honest about what it
    // cannot start without a document.
    openCatalogue();

    const compress = within(grid()).getByRole("button", { name: /compress a pdf/i });
    expect(compress).toBeDisabled();
    expect(compress).toHaveAttribute("title", "Open a document to use this tool");

    // A card that needs no document is still offered: search works across the library.
    expect(within(grid()).getByRole("button", { name: /find text/i })).toBeEnabled();
  });
});
