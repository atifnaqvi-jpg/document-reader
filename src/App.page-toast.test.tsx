/**
 * P3.6 S3.2: a floating notice overlays the page (design §2).
 *
 * ## The rule, and the defect it replaces
 *
 * Design §2 keeps the page area's three behaviours apart: a pane **resizes** the page (S3.1),
 * a floating surface **overlays** it, and a banner sits **above** it (S3.3). Before this step
 * DocuPro had no overlaying surface over the page at all. The nearest thing was the Fill & Sign
 * refusal, rendered as a plain `<p class="form-notice">` *after* `.page-stage` in the scrolling
 * `.viewer-canvas` column. It therefore landed below the raster: on a zoomed page the user drew
 * a refused stroke near the top and the sentence explaining it appeared off-screen underneath,
 * and it took a line of the column's layout whether or not anything had been refused.
 *
 * ## What a mounted test can and cannot prove
 *
 * jsdom does not lay out, so "the page is unchanged" cannot be measured here. It is proved in two
 * halves, the same way S3.1 proved the pane resizes:
 *
 *   1. here -- the toast is a **descendant of the page**, not a sibling of it in the scrolling
 *      column. A notice in the column is the defect; one inside `.page-stage` is anchored to
 *      the sheet it describes.
 *   2. in `src-tauri/tests/app_css_chrome.rs` -- `position: absolute`, which is the CSS fact
 *      that takes the box out of flow and is what "leaves layout untouched" means.
 *
 * The second half is why this file asserts containment rather than a computed position: a
 * component test that claimed "it does not move the page" would be inventing a measurement.
 *
 * ## The mutations this is written against
 *
 * 1. Render the toast after `.page-stage` instead of inside it -> the containment case dies.
 * 2. Render it unconditionally -> the "nothing refused yet" assertion dies.
 * 3. Give it `role="alert"` -> the status case dies. A refusal is a rule the user hit, not a
 *    failure of the application; UX-701 and the existing Fill & Sign surface both say so.
 * 4. Let a refusal outlive its document -> the third case dies; the notice would follow the
 *    user to a document that never refused anything.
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

// The library sidebar's landmark. Home lists recent titles too, so library clicks are scoped.
const library = () => screen.getByRole("complementary", { name: "Library" });

const maastricht: LibraryEntry = {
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

const other: LibraryEntry = {
  id: "other",
  title: "Other book",
  author: null,
  pages: 2,
  format: "pdf",
  path: "/books/other.pdf",
  missing: false,
  addedAt: 3,
  lastOpenedAt: 4,
  encrypted: false,
};

/** A mounted shell with two documents, and every read the viewer and providers make. */
function shellWithDocument(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [maastricht, other]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => []);
  fake.on("list_form_fields", () => []);
  fake.on("redact_marks", () => []);
  fake.on("get_index_status", () => null);
  fake.on("get_page_text_runs", () => []);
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

/** Opens a document through the row a user actually clicks. */
async function openDocument(title: string) {
  fireEvent.click(await within(library()).findByText(title));
  await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
}

/**
 * A press on the placement surface. jsdom has no `PointerEvent`, so a real `MouseEvent` carrying
 * the coordinates is dispatched under the pointer type name -- what a browser's pointer event is,
 * plus the fields the surface reads.
 */
function press(element: HTMLElement, x: number, y: number) {
  const options = { clientX: x, clientY: y, bubbles: true, cancelable: true };
  fireEvent(element, new MouseEvent("pointerdown", options));
  fireEvent(element, new MouseEvent("pointerup", options));
}

/** Turns on Fill & Sign's typed mode and clicks the page with no text, which is refused. */
function refuseATypedSignature() {
  // P3.7.4: Fill & Sign's controls live in its own panel now, reached from the catalogue card.
  // Open that panel the way a user would before turning the mode on.
  fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
  fireEvent.click(
    within(screen.getByRole("list", { name: "Tool catalogue" })).getByRole("button", {
      name: "Fill & Sign",
    }),
  );
  fireEvent.click(screen.getByRole("radio", { name: /typed/i }));
  fireEvent.click(screen.getByRole("button", { name: /place a signature/i }));
  press(screen.getByTestId("fillsign-surface"), 120, 300);
}

describe("P3.6 S3.2: a page notice overlays the page (design §2)", () => {
  it("anchors the notice to the page instead of adding a line below it", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument("Maastricht");

    // Nothing has been refused, so there is no notice to show.
    expect(screen.queryByTestId("page-toast")).toBeNull();

    refuseATypedSignature();

    const stage = document.querySelector(".page-stage");
    expect(stage, "the page must be on screen").not.toBeNull();
    const toast = screen.getByTestId("page-toast");

    // Anchored to the sheet: a descendant of the page stage. The defect was a sibling of it in
    // the scrolling column, which put the sentence below the raster rather than over it.
    expect(
      stage!.contains(toast),
      "the notice must float over the page, not sit below it in the scrolling column",
    ).toBe(true);

    // And it overlays the page rather than replacing it.
    expect(screen.getByAltText("Page 1")).toBeInTheDocument();
  });

  it("reports the refusal as a status naming the reason", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument("Maastricht");

    refuseATypedSignature();

    const toast = screen.getByTestId("page-toast");
    // A refusal is a rule the user hit (I-F7), not a failure of the app, so it is a status
    // rather than an alert. `role="alert"` here would announce an error the user did not make.
    expect(toast).toHaveAttribute("role", "status");
    expect(toast).toHaveTextContent(/needs text/i);
  });

  it("does not carry a refusal into the next document", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument("Maastricht");
    refuseATypedSignature();
    expect(screen.getByTestId("page-toast")).toBeInTheDocument();

    await openDocument("Other book");

    // The refusal belonged to the page it was raised against; following the user to a document
    // that was never refused would report a rule the new page never broke.
    expect(screen.queryByTestId("page-toast")).toBeNull();
  });
});
