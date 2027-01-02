/**
 * P3.6 S3.3: a banner sits **above** the page area and shrinks it (design §2).
 *
 * ## The rule, and the defect it replaces
 *
 * Design §2 gives the page area three behaviours and keeps them apart: a pane **resizes** the
 * page (S3.1), a floating surface **overlays** it (S3.2), and a banner sits **above** it in the
 * page column, taking height from the page area rather than floating over it. The banner that
 * belongs to the page is the read-only notice for a password-protected document.
 *
 * It was rendered as the first child of `.viewer-canvas` -- the box that *scrolls*. That is not
 * "above the page area", it is "at the top of the page's scroll range": on a zoomed page the user
 * scrolls down and the sentence explaining why the document is read-only scrolls out of view, and
 * it takes a line of the scroll rather than shrinking the visible page. The two are
 * indistinguishable until you scroll; both leave the banner in flow.
 *
 * ## What a mounted test can and cannot prove
 *
 * jsdom does not lay out, so "the page area shrinks" cannot be measured here. It is proved in two
 * halves, the same way S3.1 and S3.2 proved theirs:
 *
 *   1. here -- the banner is a **sibling of the scrolling page area inside the viewer column**,
 *      not a descendant of it. A banner inside `.viewer-canvas` is the defect, whichever scroll
 *      position it happens to occupy.
 *   2. in `src-tauri/tests/app_css_chrome.rs` -- `flex-shrink: 0` on the banner and `flex: 1` on
 *      the page area, which is the pair that makes the page give up the height.
 *
 * ## The mutations this is written against
 *
 * 1. Put the banner back inside `.viewer-canvas` -> the containment case dies.
 * 2. Render it unconditionally (it is document-scoped) -> the lifetime case dies: a read-only
 *    claim about document A must not follow the user to document B.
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

const protectedDoc: LibraryEntry = {
  id: "protected",
  title: "Protected",
  author: null,
  pages: 2,
  format: "pdf",
  path: "/books/protected.pdf",
  missing: false,
  addedAt: 1,
  lastOpenedAt: 2,
  encrypted: true,
};

const plainDoc: LibraryEntry = {
  id: "plain",
  title: "Plain",
  author: null,
  pages: 2,
  format: "pdf",
  path: "/books/plain.pdf",
  missing: false,
  addedAt: 3,
  lastOpenedAt: 4,
  encrypted: false,
};

/** A mounted shell with one protected and one plain document, and every read they make. */
function shellWithDocuments(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [protectedDoc, plainDoc]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => []);
  fake.on("list_form_fields", () => []);
  fake.on("redact_marks", () => []);
  fake.on("get_index_status", () => null);
  fake.on("get_page_text_runs", () => []);
  fake.on("get_document_page_count", () => 2);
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

describe("P3.6 S3.3: a banner sits above the page area (design §2)", () => {
  it("places the banner above the page area, not inside its scroll range", async () => {
    backend = shellWithDocuments();
    render(<Root />);
    await openDocument("Protected");

    const banner = document.querySelector(".encrypted-banner");
    expect(banner, "a protected document shows its read-only banner").not.toBeNull();
    expect(banner).toHaveTextContent(/Password-protected/);

    const canvas = document.querySelector(".viewer-canvas");
    expect(canvas, "the page area must be on screen").not.toBeNull();

    // Not inside the scrolling page area: a banner at the top of the scroll range is exactly the
    // defect this step removes -- it scrolls away with the page it describes.
    expect(canvas!.contains(banner!)).toBe(false);
    expect(banner!.contains(canvas!)).toBe(false);

    // A sibling in the viewer column, and above it in document order, so the column layout can
    // give the page area the height the banner takes.
    expect(banner!.parentElement).toBe(canvas!.parentElement);
    const members = Array.from(banner!.parentElement!.children);
    expect(members.indexOf(banner!)).toBeLessThan(members.indexOf(canvas!));

    // The banner shifts the page; it does not replace it.
    expect(screen.getByAltText("Page 1")).toBeInTheDocument();
    expect(canvas!.querySelector(".page-stage")).not.toBeNull();
  });

  it("shows the banner for the protected document only", async () => {
    backend = shellWithDocuments();
    render(<Root />);
    await openDocument("Protected");
    expect(document.querySelector(".encrypted-banner")).not.toBeNull();

    await openDocument("Plain");

    // The claim is about the document that is open. Carrying it to a document that was never
    // protected would state something false about the file on screen.
    expect(document.querySelector(".encrypted-banner")).toBeNull();
    expect(document.querySelector(".viewer-canvas")).not.toBeNull();
  });
});
