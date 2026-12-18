/**
 * P3.8.6 — S5.1/S5.2: the selection menu on the selectable-text surface.
 *
 * ## What this pins
 *
 * 1. **S5.1 (Q3):** selecting text on a page that is not born-digital offers **Recognize text**,
 *    and invoking it calls `index_document` for the document. Selecting text on a born-digital
 *    page does not offer it. Automatic indexing at import is untouched (Q3's addition, not a
 *    replacement).
 * 2. **The image-only case (P3.8.5):** a page whose outcome is `nothing` has no text layer, so
 *    the drag is a region selection on the raster — the place the user discovers text is
 *    unselectable — and the menu offers the action. The page outcome comes from
 *    `IndexStatus.pageOutcomes` through `isImageOnlyPage` / `pageOutcome`.
 * 3. **S5.2:** the menu **anchors to the selection, not the pointer**. The assertion moves the
 *    pointer to coordinates far from the selection and requires the menu to sit on the selected
 *    run's box (or the dragged rectangle), with icon actions in row 1 and labelled actions in
 *    row 2.
 * 4. **The product wording:** on a page whose text is derived from recognition (or has none) the
 *    menu quotes P3.8.1 §2 with its limits; on a born-digital page it does not.
 * 5. **The actions are real:** Highlight writes the selected run's PDF rect through the existing
 *    annotation path; Copy writes the selected text to the clipboard.
 *
 * ## The mutations this is written against
 *
 * 1. Offer "Recognize text" unconditionally (drop the outcome check) → the born-digital case
 *    fails on the missing-button assertion.
 * 2. Anchor the menu to the mouse position instead of the selection → the two anchoring cases
 *    fail.
 * 3. Drop the P3.8.1 §2 note → the recognised/image-only cases fail on the wording.
 * 4. Make Recognize text a no-op or target the wrong command → the invocation cases fail.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { EditorProvider } from "../state/EditorProvider";
import type { IndexStatus, LibraryEntry, PageOutcome, PageTextRun } from "../api/types";
import { installFakeBackend } from "../test/tauri";
import type { FakeBackend } from "../test/tauri";
import { ViewerPane } from "./ViewerPane";

const RENDERED = { bytes: "AAAA", width: 1224, height: 1584 };

const entry: LibraryEntry = {
  id: "doc-1",
  title: "A Scanned Book",
  author: null,
  pages: 3,
  format: "pdf",
  path: "/books/a.pdf",
  missing: false,
  addedAt: 1,
  lastOpenedAt: 2,
  encrypted: false,
};

/**
 * One run as the backend describes it. The viewer's default zoom is 2 and the rendered page is
 * 1224×1584, so the page is 792pt tall at scale 2 and this rect maps to
 * `left 144, top 360, width 256, height 24` (`x 72..200`, `y 600..612`).
 */
function makeRun(overrides: Partial<PageTextRun> = {}): PageTextRun {
  return {
    runId: { opIndex: 7, operandPath: [1] },
    text: "Hello",
    operator: "Tj",
    fontKey: "F1",
    fontName: "Helvetica",
    fontSize: 12,
    rect: { x0: 72, y0: 600, x1: 200, y1: 612 },
    width: 120,
    admissibility: { editable: true, gate: null, message: null },
    pairConfidence: "strong",
    fragmentCount: 1,
    ...overrides,
  };
}

let open: FakeBackend | null = null;

afterEach(() => {
  open?.teardown();
  open = null;
  window.getSelection()?.removeAllRanges();
});

function mountViewer(opts: {
  runs?: PageTextRun[];
  outcomes?: PageOutcome[];
  status?: IndexStatus | null;
} = {}) {
  const backend = installFakeBackend();
  backend.on("list_annotations", () => []);
  backend.on("list_form_fields", () => []);
  backend.on("get_app_state", () => null);
  backend.on("set_app_state", () => null);
  backend.on("get_document_page_render", () => RENDERED);
  backend.on("get_document_page_count", () => 3);
  backend.on("get_page_text_runs", () => opts.runs ?? []);
  backend.on("get_index_status", () =>
    opts.status !== undefined
      ? opts.status
      : {
          state: "done",
          done: 1,
          total: 1,
          pageOutcomes: opts.outcomes ?? [{ outcome: "textLayer", page: 0 }],
        },
  );
  backend.on("index_document", () => ({
    pagesIndexed: 1,
    pagesSkipped: 0,
    pagesText: 1,
    pagesRecognized: 0,
    pagesImageOnly: 0,
    cancelled: false,
  }));
  backend.on("add_annotation", (args) => ({
    id: "ann-1",
    documentId: "doc-1",
    page: args.page,
    kind: args.kind,
    data: args.data,
    text: args.text ?? null,
    createdAt: 1,
    modifiedAt: 1,
  }));

  const view = render(
    <EditorProvider documentId="doc-1" page={0}>
      <ViewerPane entry={entry} />
    </EditorProvider>,
  );
  open = backend;
  return { backend, view };
}

/** Selects one span's text through the real Selection API and releases over it. */
async function selectText(text: string, at: { clientX: number; clientY: number } = { clientX: 0, clientY: 0 }) {
  const span = await screen.findByText(text);
  const range = document.createRange();
  range.selectNodeContents(span);
  const selection = window.getSelection();
  selection?.removeAllRanges();
  selection?.addRange(range);
  fireEvent.mouseUp(span, at);
  return span;
}

const menu = () => screen.findByRole("menu", { name: "Selection actions" });

describe("P3.8.6: S5.1 — Recognize text in the selection menu", () => {
  it("does not offer Recognize text on a born-digital page", async () => {
    mountViewer({
      runs: [makeRun()],
      outcomes: [{ outcome: "textLayer", page: 0 }],
    });

    await selectText("Hello");
    const selectionMenu = await menu();

    expect(
      within(selectionMenu).queryByRole("button", { name: /recogni[sz]e text/i }),
    ).toBeNull();
    // Two rows (S5.2): icon actions first, labelled actions second.
    const quick = within(selectionMenu).getByRole("group", { name: "Quick actions" });
    const labelled = within(selectionMenu).getByRole("group", { name: "More actions" });
    expect(within(quick).getByRole("button", { name: "Copy" })).toBeInTheDocument();
    expect(within(quick).getByRole("button", { name: "Highlight" })).toBeInTheDocument();
    expect(within(quick).getByRole("button", { name: "Underline" })).toBeInTheDocument();
    expect(within(quick).getByRole("button", { name: "Strikeout" })).toBeInTheDocument();
    expect(within(labelled).getByRole("button", { name: "Copy text" })).toBeInTheDocument();
    // BORN-DIGITAL: no recognition statement, because the text is the page's own.
    expect(selectionMenu).not.toHaveTextContent(/Selectable text from recognition/i);
  });

  it("offers Recognize text on a recognised page, quotes P3.8.1 §2, and runs recognition", async () => {
    const { backend } = mountViewer({
      runs: [makeRun()],
      outcomes: [{ outcome: "recognised", page: 0 }],
    });

    await selectText("Hello");
    const selectionMenu = await menu();
    const recognise = within(selectionMenu).getByRole("button", { name: "Recognize text" });

    // The wording is P3.8.1 §2 verbatim: the headline plus every limit, never the headline alone.
    expect(selectionMenu).toHaveTextContent(
      "Selectable text from recognition — and it can be wrong.",
    );
    expect(selectionMenu).toHaveTextContent("derived from recognition and may be imperfect");
    expect(selectionMenu).toHaveTextContent("invisible by construction");
    expect(selectionMenu).toHaveTextContent("No claim of recognition accuracy is made");
    expect(selectionMenu).toHaveTextContent("English only and Windows only are unchanged");

    expect(backend.callsTo("index_document")).toHaveLength(0);
    fireEvent.click(recognise);
    await waitFor(() => expect(backend.callsTo("index_document")).toHaveLength(1));
    expect(backend.callsTo("index_document")[0]).toEqual({ documentId: "doc-1" });
  });

  it("offers Recognize text on an image-only page via a region selection, and runs recognition", async () => {
    const { backend } = mountViewer({
      runs: [],
      outcomes: [
        {
          outcome: "nothing",
          page: 0,
          reason: "text recognition found no words on the page",
        },
      ],
    });

    // The page has no text layer, so the selection is a drag over the raster: that is where the
    // user discovers text is unselectable.
    const layer = await screen.findByTestId("selection-layer");
    await waitFor(() => expect(layer).toHaveAttribute("data-region-selection", "true"));
    // jsdom has no `PointerEvent`; a MouseEvent carrying the pointer event's name reaches the
    // same React handler and keeps the coordinates the drag needs.
    fireEvent(layer, new MouseEvent("pointerdown", { bubbles: true, clientX: 100, clientY: 120 }));
    fireEvent(layer, new MouseEvent("pointermove", { bubbles: true, clientX: 300, clientY: 240 }));
    fireEvent(layer, new MouseEvent("pointerup", { bubbles: true, clientX: 300, clientY: 240 }));

    const selectionMenu = await menu();
    const recognise = within(selectionMenu).getByRole("button", { name: "Recognize text" });
    expect(selectionMenu).toHaveTextContent(
      "Selectable text from recognition — and it can be wrong.",
    );
    // Anchored to the selection rectangle (100..300 × 120..240): centre x=200, top y=120.
    expect(selectionMenu.style.left).toBe("200px");
    expect(selectionMenu.style.top).toBe("120px");

    fireEvent.click(recognise);
    await waitFor(() => expect(backend.callsTo("index_document")).toHaveLength(1));
    expect(backend.callsTo("index_document")[0]).toEqual({ documentId: "doc-1" });
  });

  it("does not offer Recognize text when the page outcome is unknown", async () => {
    mountViewer({ runs: [makeRun()], status: null });

    await selectText("Hello");
    const selectionMenu = await menu();
    expect(
      within(selectionMenu).queryByRole("button", { name: /recogni[sz]e text/i }),
    ).toBeNull();
  });
});

describe("P3.8.6: S5.2 — the menu anchors to the selection, not the pointer", () => {
  it("sits on the selected run's box when the pointer is far away", async () => {
    mountViewer({
      runs: [makeRun()],
      outcomes: [{ outcome: "textLayer", page: 0 }],
    });

    // The pointer is at (900, 700); the run box is left 144, top 360, width 256 → centre 272.
    await selectText("Hello", { clientX: 900, clientY: 700 });
    const selectionMenu = await menu();

    expect(selectionMenu.style.left).toBe("272px");
    expect(selectionMenu.style.top).toBe("360px");
  });

  it("marks a selection through the annotation path with the run's PDF rect", async () => {
    const { backend } = mountViewer({
      runs: [makeRun()],
      outcomes: [{ outcome: "textLayer", page: 0 }],
    });

    await selectText("Hello");
    const selectionMenu = await menu();
    fireEvent.click(within(selectionMenu).getByRole("button", { name: "Highlight" }));

    await waitFor(() => expect(backend.callsTo("add_annotation")).toHaveLength(1));
    const call = backend.callsTo("add_annotation")[0]!;
    expect(call.page).toBe(0);
    expect(call.kind).toBe("highlight");
    expect(call.text).toBe("Hello");
    expect(JSON.parse(String(call.data)).rects).toEqual([[72, 600, 200, 612]]);
  });

  it("copies the selected text to the clipboard", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    });
    mountViewer({
      runs: [makeRun()],
      outcomes: [{ outcome: "textLayer", page: 0 }],
    });

    await selectText("Hello");
    const selectionMenu = await menu();
    fireEvent.click(within(selectionMenu).getByRole("button", { name: "Copy text" }));

    await waitFor(() => expect(writeText).toHaveBeenCalledWith("Hello"));
  });
});
