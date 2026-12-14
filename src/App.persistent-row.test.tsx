/**
 * P3.7.5: the persistent row is only Undo / Redo / Save + the page indicator.
 *
 * ## Why the row has to be an object with a name
 *
 * The defect P3.7 exists for is accretion: `EditorPane` grew one fieldset at a time until the
 * page began ~470 px down. The row is the part that is allowed to stay mounted, so it is the
 * part that must be pinned: "Undo / Redo / Save and the page indicator remain the only persistent
 * controls" is a statement about *which* controls are on screen while no tool is chosen, and a
 * count alone would pass on a row of five renamed buttons. This file therefore names every
 * control in the row and fails **by name** when a sixth appears.
 *
 * ## What moved, and where it went
 *
 * `Delete annotation` was the sixth control. It is not an action taken while working -- it acts
 * on the mark the user selected, the same way the style controls act on the tool the rail put in
 * force -- so it belongs in the tool-settings region, beside the selection that enables it
 * (UX-404: "selecting enables Delete annotation"). It must still be reachable, so the test
 * selects a mark through the page overlay, which is the path a user takes, and finds the control
 * by its label in its new home.
 *
 * ## Why this mounts the application
 *
 * The P3.4 defect class is a surface that exists and is mounted by nothing. A component test on
 * `EditorPane` would pass with the row wired into no shell at all. This drives `Root`, opens a
 * document through the library row, and reads the accessibility tree.
 *
 * ## The mutations this is written against
 *
 * 1. Re-add `Delete annotation` to the persistent row → the row's named-control list dies.
 * 2. Drop the Delete control from the settings region → the "selected mark is deletable" case
 *    dies: the capability moved to a place that renders nothing.
 * 3. Render a tool's fieldset inside the row → the "no fieldset in the row" assertion dies.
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

// Home lists recent document titles too, so a library click is scoped to the sidebar.
const library = () => screen.getByRole("complementary", { name: "Library" });

/** The tool-settings region S2.3 built -- where a tool's settings, and the selection's, live. */
const settings = () => screen.getByRole("region", { name: "Tool settings" });

/** The persistent row, by the accessible name P3.7.5 gives it. */
const row = () => screen.getByRole("group", { name: "Document actions" });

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

/** A saved highlight on page 0, so the page overlay draws a mark a user can select. */
const highlight: Annotation = makeAnnotation({
  id: "ann-highlight",
  documentId: "maastricht",
  page: 0,
  kind: "highlight",
  data: JSON.stringify({ v: 1, rects: [[72, 600, 140, 612]], color: "#fff3b0" }),
  text: null,
});

/** A mounted shell holding one document with one saved highlight, and every read the app makes. */
function shellWithDocument(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => [{ ...highlight }]);
  fake.on("list_form_fields", () => []);
  fake.on("redact_marks", () => []);
  fake.on("get_index_status", () => null);
  fake.on("get_index_trace_path", () => "/tmp/index.log");
  fake.on("get_page_text_runs", () => []);
  fake.on("get_document_page_count", () => 3);
  fake.on("get_document_page_render", () => ({
    page: 0,
    width: 612,
    height: 792,
    pngBase64: "",
  }));
  fake.on("compress_availability", () => null);
  fake.on("get_signature_badge", () => ({
    badge: "unsigned",
    signer: null,
    signedAt: null,
    coversWholeDocument: false,
    modifiedSinceSigned: false,
    trust: "not checked",
    detail: null,
  }));
  fake.on("list_signing_certificates", () => ({ certificates: [], skipped: [] }));
  fake.on("list_trust_anchors", () => []);
  fake.on("list_trust_crls", () => []);
  fake.on("remove_annotation", () => null);
  return fake;
}

/** Opens the document through the row a user actually clicks. */
async function openDocument() {
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() =>
    expect(screen.getByRole("region", { name: "Editing tools" })).toBeInTheDocument(),
  );
}

describe("P3.7.5: the persistent row is Undo / Redo / Save + the page indicator", () => {
  it("names every control in the row and holds nothing else", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    const persistent = row();
    // Named individually, in the order a user reads them. A count would pass on five buttons
    // named differently, which is how the row would drift back into a toolbar.
    const controls = within(persistent)
      .getAllByRole("button")
      .map((button) => button.textContent?.trim() ?? "");
    expect(controls).toEqual(["Undo", "Redo", "Save edits…", "Overwrite original…"]);

    // The page is an *indicator*, not an operation: it names what the page tools act on and
    // stays on screen whether or not their panel is open (P3.7.3).
    expect(within(persistent).getByLabelText("Page")).toBeInTheDocument();

    // A tool's settings are not row controls. A fieldset here is the always-on column returning
    // one group at a time, and it fails here rather than as an unexplained 400 px of height.
    expect(persistent.querySelector("fieldset")).toBeNull();
    expect(persistent.querySelector("legend")).toBeNull();

    // And no annotation action has crept in: Delete left the row in this row.
    for (const name of ["Delete annotation", "Decrypt a copy…", "Protect…", "Sign…"]) {
      expect(within(persistent).queryByRole("button", { name }), name).toBeNull();
    }
  });

  it("does not offer Delete annotation until a mark is selected", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // Nothing selected: no Delete anywhere, because there is nothing to delete. The old row
    // showed it permanently, disabled -- a control that took a row's width while unusable.
    expect(screen.queryByRole("button", { name: "Delete annotation" })).toBeNull();
    expect(within(row()).queryByRole("button", { name: "Delete annotation" })).toBeNull();

    // Select the saved highlight the way a user does, by clicking it on the page.
    fireEvent.click(screen.getByRole("button", { name: "highlight annotation" }));

    // It is in the tool-settings region, beside the selection that enables it -- and enabled,
    // which is what UX-404 asks for. It is *not* in the persistent row.
    const deleteButton = within(settings()).getByRole("button", { name: "Delete annotation" });
    expect(deleteButton).toBeEnabled();
    expect(within(row()).queryByRole("button", { name: "Delete annotation" })).toBeNull();
  });

  it("deletes the selected mark from its new home and leaves the row untouched", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    fireEvent.click(screen.getByRole("button", { name: "highlight annotation" }));
    fireEvent.click(within(settings()).getByRole("button", { name: "Delete annotation" }));

    await waitFor(() => expect(backend!.callsTo("remove_annotation")).toHaveLength(1));
    expect(backend!.callsTo("remove_annotation")[0]).toMatchObject({
      annotationId: highlight.id,
    });

    // The row is unchanged by the deletion: it is chrome about the document, not about the mark.
    expect(
      within(row())
        .getAllByRole("button")
        .map((button) => button.textContent?.trim() ?? ""),
    ).toEqual(["Undo", "Redo", "Save edits…", "Overwrite original…"]);
  });
});
