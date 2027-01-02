/**
 * P3.6 S3.1: an open pane resizes the page (design §2).
 *
 * ## The rule this pins
 *
 * Design §2 separates the page area's three behaviours: a pane **resizes** the page, a floating
 * menu **overlays** it, a banner sits **above** it. Before this step DocuPro had only the first
 * behaviour *and applied it to nothing*: `CommentPane` was mounted as the next block in the
 * scrolling `.content` column, so it rendered below the page rather than beside it, and the page
 * kept its full width whether or not the pane was showing.
 *
 * ## What a mounted test can and cannot prove
 *
 * jsdom does not lay out, so "the page narrows" is asserted in two places: here, where the pane
 * and the page column must be members of one row in the real tree (a sibling relationship, not a
 * descendant one, so a later edit cannot re-bury the pane under the viewer); and in
 * `src-tauri/tests/app_css_chrome.rs`, which reads the flex declarations that do the narrowing.
 * The P3.4 defect class -- a surface that exists but is mounted somewhere it cannot be seen --
 * is why the mounting is proven by the real application, not by rendering `CommentPane` alone.
 *
 * ## The mutations this is written against
 *
 * 1. Move `CommentPane` back below the row (outside `.document-view`) -> the sibling assertion
 *    dies.
 * 2. Nest the pane inside the page column -> `pane.parentElement` is no longer the row and
 *    `contains` flips; both cases die.
 * 3. Replace the viewer with the pane rather than placing it beside the page -> the second case
 *    dies at the page heading and the page input.
 * 4. Make the pane's close control a no-op, or make the header toggle write the wrong state ->
 *    the third case dies. Design §5.4 names "panels that never close" as the anti-pattern this
 *    shell removes, so the pane must be closable and re-openable; a pane that cannot close is
 *    the defect, not the feature.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { installFakeBackend, makeAnnotation, type FakeBackend } from "./test/tauri";
import type { Annotation, LibraryEntry } from "./api/types";

let backend: FakeBackend | null = null;

afterEach(() => {
  backend?.teardown();
  backend = null;
});

// The library sidebar's landmark. Home lists recent titles too, so library clicks are scoped.
const library = () => screen.getByRole("complementary", { name: "Library" });

/** The pane's landmark. It is a `<section>` with an accessible name, so it is a region. */
const comments = () => screen.getByRole("region", { name: "Comments" });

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

/** P3.18.1 D4: a document with a saved annotation opens its Comments pane; the pane tests use
 * this row so the default rule puts the pane on screen. */
const savedNote: Annotation = makeAnnotation({
  id: "ann-note",
  documentId: "maastricht",
  page: 0,
  kind: "note",
  data: JSON.stringify({ v: 1, x: 72, y: 600, text: "A note" }),
  text: "A note",
});

/** A mounted shell holding one document, with every read the viewer and providers make. */
function shellWithDocument(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => [{ ...savedNote }]);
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
  await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
}

describe("P3.6 S3.1: an open pane sits beside the page, in one row (design §2)", () => {
  it("places the Comments pane and the page column as siblings in the row", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    const row = document.querySelector(".document-view");
    expect(row, "the page area must be one row that holds the page and its pane").not.toBeNull();

    const column = row!.querySelector(".page-column");
    expect(column, "the page column must be the row's page member").not.toBeNull();

    const pane = comments();
    // The pane is a member of the row, not a block below it and not a child of the page.
    expect(pane.parentElement).toBe(row);
    expect(column!.contains(pane)).toBe(false);
    expect(pane.contains(column!)).toBe(false);

    // Left to right: the page column, then the pane. A pane placed before the page would be a
    // *left* pane, which is the rail's slot, not the document-level browsing slot.
    const members = Array.from(row!.children);
    expect(members.indexOf(column!)).toBeGreaterThanOrEqual(0);
    expect(members.indexOf(pane)).toBeGreaterThan(members.indexOf(column!));
  });

  it("keeps the page itself mounted while the pane is open", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // The pane resizes the page; it does not replace it. Both are on screen at once.
    expect(comments()).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();
    expect(screen.getByLabelText("Page number")).toBeInTheDocument();
    expect(document.querySelector(".page-stage")).not.toBeNull();
  });

  it("can be closed from its own control and re-opened, leaving the page and the row in place", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // §5.4: a panel that never closes is the anti-pattern. Its close control belongs to the panes
    // themselves and lives at the top of the pane, so it is found by its accessible name.
    fireEvent.click(within(comments()).getByRole("button", { name: "Close Comments" }));

    // The pane is gone from the row, and the page now has the row to itself -- still mounted, and
    // still in the row (the row is the page area whether or not a pane is open).
    expect(screen.queryByRole("region", { name: "Comments" })).toBeNull();
    const row = document.querySelector(".document-view");
    expect(row).not.toBeNull();
    expect(row!.querySelector(".page-column")).not.toBeNull();
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();

    // Re-opening from the view menu brings it back beside the page, in the same row.
    fireEvent.click(screen.getByRole("button", { name: "Menu" }));
    fireEvent.click(screen.getByRole("menuitem", { name: /comments pane/i }));
    expect(comments().parentElement).toBe(document.querySelector(".document-view"));
  });
});
