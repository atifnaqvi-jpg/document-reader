/**
 * P3.14.1: the on-page text-edit surface.
 *
 * Mounted-App tests: the rail's Edit text icon enters text-edit mode, a click on a run opens
 * the inline box over it, typing updates the preview in the run's font and size, and the
 * tick/Enter commits one write while the cross/Escape cancels without writing.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { installFakeBackend, type FakeBackend } from "./test/tauri";
import type { LibraryEntry, PageTextRun } from "./api/types";

let backend: FakeBackend | null = null;

afterEach(() => {
  backend?.teardown();
  backend = null;
});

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

const run: PageTextRun = {
  runId: { opIndex: 3, operandPath: [0] },
  text: "ALPHA",
  operator: "Tj",
  fontKey: "F1",
  fontName: "Helvetica",
  fontSize: 24,
  rect: { x0: 72, y0: 700, x1: 110, y1: 724 },
  width: 38.7,
  admissibility: { editable: true, gate: null, message: null },
  pairConfidence: "strong",
  fragmentCount: 1,
};

const library = () => screen.getByRole("complementary", { name: "Library" });
const rail = () => screen.getByRole("navigation", { name: "Tool modes" });
const grid = () => screen.getByRole("list", { name: "Tool catalogue" });

function shellWithDocument(
  runs: PageTextRun[] = [run],
  options: { pages?: number; runsFor?: (page: number) => PageTextRun[] } = {},
): FakeBackend {
  const pageCount = options.pages ?? 3;
  const fake = installFakeBackend();
  fake.on("list_library", () => [{ ...pdf, pages: pageCount }]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => []);
  fake.on("redact_marks", () => []);
  fake.on("list_form_fields", () => []);
  fake.on("get_page_text_runs", (args) =>
    options.runsFor ? options.runsFor((args as { page: number }).page) : runs,
  );
  fake.on("get_document_page_count", () => pageCount);
  fake.on("get_document_page_render", (args) => ({
    page: (args as { page: number }).page,
    width: 1224,
    height: 1584,
    pngBase64: "",
  }));
  fake.on("compress_availability", () => null);
  fake.on("get_index_status", () => null);
  fake.on("get_index_trace_path", () => "/tmp/index.log");
  fake.on("list_signing_certificates", () => ({ certificates: [], skipped: [] }));
  fake.on("list_signature_fields", () => []);
  fake.on("signing_ceremony", () => ({
    documentId: "maastricht",
    state: "unsigned",
    pfxPath: null,
    storeCertificateDerHex: null,
    certificationLevel: null,
    reason: null,
    location: null,
    signedPath: null,
    lastFailure: null,
    updatedAt: 0,
  }));
  fake.on("list_trust_anchors", () => []);
  fake.on("list_trust_crls", () => []);
  fake.on("get_signature_badge", () => ({
    badge: "unsigned",
    signer: null,
    signedAt: null,
    coversWholeDocument: false,
    modifiedSinceSigned: false,
    trust: "not checked",
    detail: null,
  }));
  return fake;
}

async function openDocument() {
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
}

/** Enters text-edit mode through the rail and clicks the run's box on the page. */
async function openInlineBox() {
  fireEvent.click(within(rail()).getByRole("button", { name: "Edit text" }));
  const runBox = await screen.findByRole("button", { name: /^Edit text: ALPHA/ });
  fireEvent.click(runBox);
  return screen.findByTestId("inline-edit-box");
}

function editResult(path = "/books/maastricht (edited 1).pdf") {
  return {
    path,
    inverse: { page: 0, opIndex: 3, operandPath: [0], oldBytes: [65], newBytes: [66] },
    text: "ALPHABETIC",
  };
}

describe("P3.14.1 — the Edit text rail mode and inline box", () => {
  it("the edit text rail icon enters text-edit mode and a click opens the inline box", async () => {
    const fake = shellWithDocument();
    backend = fake;
    render(<Root />);
    await openDocument();

    const editIcon = within(rail()).getByRole("button", { name: "Edit text" });
    expect(editIcon).toHaveAttribute("aria-pressed", "false");
    expect(screen.queryByTestId("inline-edit-box")).toBeNull();

    fireEvent.click(editIcon);
    expect(editIcon).toHaveAttribute("aria-pressed", "true");
    // The mode fetches the page's runs and draws the clickable boxes over the page.
    const runBox = await screen.findByRole("button", { name: /^Edit text: ALPHA/ });
    expect(screen.queryByTestId("inline-edit-box")).toBeNull();

    fireEvent.click(runBox);
    const box = await screen.findByTestId("inline-edit-box");
    // The box is anchored over the run's printed box and shows a visible tick/cross bar.
    expect(box.style.left).not.toBe("");
    expect(box.style.top).not.toBe("");
    expect(screen.getByRole("button", { name: "Commit text edit" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Cancel text edit" })).toBeInTheDocument();

    // Typing shows the preview in the run's own font and size (Helvetica fallback).
    const input = screen.getByLabelText('Edit "ALPHA" on the page') as HTMLInputElement;
    expect(input.value).toBe("ALPHA");
    expect(input.style.fontFamily).toContain("Helvetica");
    expect(input.style.fontSize).toBe("48px");
  });

  it("typing shows the preview and the checkmark commits one write", async () => {
    const fake = shellWithDocument();
    backend = fake;
    fake.on("edit_page_text", () => editResult());
    render(<Root />);
    await openDocument();

    await openInlineBox();
    const input = screen.getByLabelText('Edit "ALPHA" on the page') as HTMLInputElement;
    fireEvent.change(input, { target: { value: "ALPHABETIC" } });
    // The preview is what the box shows as you type.
    expect(input.value).toBe("ALPHABETIC");

    fireEvent.click(screen.getByRole("button", { name: "Commit text edit" }));
    await waitFor(() => expect(fake.callsTo("edit_page_text")).toHaveLength(1));
    const call = fake.callsTo("edit_page_text")[0]!;
    expect(call.page).toBe(0);
    expect(call.runId).toEqual(run.runId);
    expect(call.expected).toBe("ALPHA");
    expect(call.replacement).toBe("ALPHABETIC");

    // One write, and the box closes so the page is shown again.
    await waitFor(() => expect(screen.queryByTestId("inline-edit-box")).toBeNull());
    expect(fake.callsTo("edit_page_text")).toHaveLength(1);
    expect(screen.getByAltText("Page 1")).toBeInTheDocument();
  });

  it("Enter commits and the cross or Escape cancels without writing", async () => {
    const fake = shellWithDocument();
    backend = fake;
    fake.on("edit_page_text", () => editResult());
    render(<Root />);
    await openDocument();

    // Enter is the tick.
    await openInlineBox();
    const input = screen.getByLabelText('Edit "ALPHA" on the page') as HTMLInputElement;
    fireEvent.change(input, { target: { value: "ALPHABETIC" } });
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(fake.callsTo("edit_page_text")).toHaveLength(1));
    await waitFor(() => expect(screen.queryByTestId("inline-edit-box")).toBeNull());

    // The cross cancels without writing.
    const runBox = await screen.findByRole("button", { name: /^Edit text: ALPHA/ });
    fireEvent.click(runBox);
    await screen.findByTestId("inline-edit-box");
    const second = screen.getByLabelText('Edit "ALPHA" on the page') as HTMLInputElement;
    fireEvent.change(second, { target: { value: "CANCELLED" } });
    fireEvent.click(screen.getByRole("button", { name: "Cancel text edit" }));
    await waitFor(() => expect(screen.queryByTestId("inline-edit-box")).toBeNull());

    // Escape cancels the open box, and a second Escape with no box leaves the mode.
    fireEvent.click(await screen.findByRole("button", { name: /^Edit text: ALPHA/ }));
    await screen.findByTestId("inline-edit-box");
    fireEvent.keyDown(document, { key: "Escape" });
    await waitFor(() => expect(screen.queryByTestId("inline-edit-box")).toBeNull());
    expect(fake.callsTo("edit_page_text")).toHaveLength(1);
    expect(within(rail()).getByRole("button", { name: "Edit text" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    fireEvent.keyDown(document, { key: "Escape" });
    await waitFor(() =>
      expect(within(rail()).getByRole("button", { name: "Edit text" })).toHaveAttribute(
        "aria-pressed",
        "false",
      ),
    );
    expect(screen.queryByRole("button", { name: /^Edit text: ALPHA/ })).toBeNull();
  });

  it("clicking outside the box on the page commits when the text is valid", async () => {
    const fake = shellWithDocument();
    backend = fake;
    fake.on("edit_page_text", () => editResult("/books/maastricht (outside).pdf"));
    render(<Root />);
    await openDocument();

    await openInlineBox();
    const input = screen.getByLabelText('Edit "ALPHA" on the page') as HTMLInputElement;
    fireEvent.change(input, { target: { value: "ALPHABETIC" } });
    const stage = document.querySelector(".page-stage");
    expect(stage).not.toBeNull();
    fireEvent.mouseDown(stage!);

    await waitFor(() => expect(fake.callsTo("edit_page_text")).toHaveLength(1));
    expect(fake.callsTo("edit_page_text")[0]!.replacement).toBe("ALPHABETIC");
    await waitFor(() => expect(screen.queryByTestId("inline-edit-box")).toBeNull());
  });
});

describe("P3.14.2 — refusal at the box and the panel-list fallback", () => {
  const REFUSAL =
    "the replacement needs 41.3pt, available 38.7pt; you can shrink the replacement to 94%, " +
    "reduce the font size to 22.5pt, extend onto the following line; or select a narrower " +
    "range, or use the annotation tools to add a note (gate: fits-width)";

  it("a refusal shows its alternatives at the box and the box stays open", async () => {
    const fake = shellWithDocument();
    backend = fake;
    let edits = 0;
    fake.on("edit_page_text", () => {
      edits += 1;
      if (edits === 1) {
        throw {
          code: "TEXT_RUN_NOT_EDITABLE",
          message: REFUSAL,
          alternatives: { shrinkPercent: 93.7, fontSize: 22.5, followingLine: true },
        };
      }
      return editResult("/books/maastricht (shrunk).pdf");
    });
    render(<Root />);
    await openDocument();

    await openInlineBox();
    const input = screen.getByLabelText('Edit "ALPHA" on the page') as HTMLInputElement;
    fireEvent.change(input, { target: { value: "ALPHABETIC" } });
    fireEvent.click(screen.getByRole("button", { name: "Commit text edit" }));

    const box = await screen.findByTestId("inline-edit-box");
    const alert = await within(box).findByRole("alert");
    expect(alert.textContent).toBe(REFUSAL);
    // The box stays open with the typed text so nothing is retyped.
    expect((screen.getByLabelText('Edit "ALPHA" on the page') as HTMLInputElement).value).toBe(
      "ALPHABETIC",
    );
    // The P3.13 alternatives and Copy replacement sit at the box, not the panel.
    const alternatives = within(box).getByRole("group", {
      name: "Ways to make the replacement fit",
    });
    expect(
      within(alternatives).getByRole("button", { name: "Shrink the replacement to 94%" }),
    ).toBeInTheDocument();
    expect(
      within(alternatives).getByRole("button", { name: "Reduce the font size to 22.5pt" }),
    ).toBeInTheDocument();
    expect(
      within(alternatives).getByRole("button", { name: "Extend onto the following line" }),
    ).toBeInTheDocument();
    expect(within(box).getByRole("button", { name: "Copy replacement" })).toBeInTheDocument();

    fireEvent.click(
      within(alternatives).getByRole("button", { name: "Shrink the replacement to 94%" }),
    );
    await waitFor(() => expect(fake.callsTo("edit_page_text")).toHaveLength(2));
    const call = fake.callsTo("edit_page_text")[1]!;
    expect(call.fit).toBe("shrink");
    expect(call.replacement).toBe("ALPHABETIC");
    await waitFor(() => expect(screen.queryByTestId("inline-edit-box")).toBeNull());
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("a list pick opens the inline box on that run", async () => {
    const honest: PageTextRun = {
      ...run,
      runId: { opIndex: 1, operandPath: [1] },
      text: "DataScien",
      rect: { x0: 72, y0: 600, x1: 199.2, y1: 612 },
      width: 108,
    };
    const orphan: PageTextRun = {
      ...run,
      runId: { opIndex: 2, operandPath: [2] },
      text: "ce",
      rect: { x0: 72, y0: 600, x1: 199.2, y1: 612 },
      width: 24,
      boxSuspicious: true,
    };
    const fake = shellWithDocument([honest, orphan]);
    backend = fake;
    render(<Root />);
    await openDocument();

    // Open the picker panel through All tools → Edit text and turn the mode on.
    fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
    fireEvent.click(within(grid()).getByRole("button", { name: "Edit text" }));
    fireEvent.click(await screen.findByRole("button", { name: "Edit text on this page" }));
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    // D5: the panel is list + settings only; the text-entry surface is the box on the page.
    const panel = screen.getByRole("group", { name: "Edit text (page 1)" });
    expect(within(panel).queryByRole("textbox")).toBeNull();
    // The overlapping orphan is not clickable on the page; the list is the way to it.
    expect(screen.queryByRole("button", { name: /^Edit text: ce/ })).toBeNull();

    fireEvent.click(within(list).getByRole("button", { name: /ce/ }));
    const box = await screen.findByTestId("inline-edit-box");
    expect(box.style.left).not.toBe("");
    const input = screen.getByLabelText('Edit "ce" on the page') as HTMLInputElement;
    expect(input.value).toBe("ce");
  });
});

describe("P3.14.3 — close-out reachability", () => {
  it("the panel toggle stays an alias for the Edit text rail mode", async () => {
    const fake = shellWithDocument();
    backend = fake;
    render(<Root />);
    await openDocument();

    const railIcon = within(rail()).getByRole("button", { name: "Edit text" });
    expect(railIcon).toHaveAttribute("aria-pressed", "false");

    fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
    fireEvent.click(within(grid()).getByRole("button", { name: "Edit text" }));
    const panelToggle = await screen.findByRole("button", { name: "Edit text on this page" });
    expect(panelToggle).toHaveAttribute("aria-pressed", "false");

    fireEvent.click(panelToggle);
    expect(railIcon).toHaveAttribute("aria-pressed", "true");
    expect(await screen.findByRole("button", { name: "Stop editing text" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(await screen.findByRole("button", { name: /^Edit text: ALPHA/ })).toBeInTheDocument();

    // Turning the same mode off from the panel flips the rail icon back too.
    fireEvent.click(screen.getByRole("button", { name: "Stop editing text" }));
    expect(railIcon).toHaveAttribute("aria-pressed", "false");
    expect(await screen.findByRole("button", { name: "Edit text on this page" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    expect(screen.queryByRole("button", { name: /^Edit text: ALPHA/ })).toBeNull();
  });
});

describe("P3.14.1 D3 — every visible page is editable (hand test: the right page of a spread)", () => {
  function openMenu() {
    fireEvent.click(screen.getByRole("button", { name: "Menu" }));
  }

  it("a click on the right-hand page of a facing spread opens the inline box on that page", async () => {
    const rightRun: PageTextRun = {
      ...run,
      runId: { opIndex: 5, operandPath: [0] },
      text: "RIGHT",
      rect: { x0: 72, y0: 700, x1: 120, y1: 724 },
    };
    const leftRun: PageTextRun = {
      ...run,
      runId: { opIndex: 4, operandPath: [0] },
      text: "LEFT",
      rect: { x0: 72, y0: 700, x1: 110, y1: 724 },
    };
    // Pages 0-based: a 5-page doc is cover alone, then the first spread is pages 2-3 (1-based)
    // = page indices 1 (left) and 2 (right).
    const fake = shellWithDocument([], {
      pages: 5,
      runsFor: (page) => (page === 1 ? [leftRun] : page === 2 ? [rightRun] : []),
    });
    backend = fake;
    render(<Root />);
    await openDocument();

    // Facing layout through the View menu; step to the first 2-up spread (pages 2-3).
    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Facing" }));
    await waitFor(() =>
      expect(document.querySelector(".viewer")).toHaveAttribute("data-layout", "facing"),
    );
    fireEvent.click(await screen.findByRole("button", { name: "Next page" }));
    await waitFor(() => expect(screen.getByAltText("Page 3")).toBeInTheDocument());

    fireEvent.click(within(rail()).getByRole("button", { name: "Edit text" }));
    // Both pages of the spread draw their clickable runs.
    await screen.findByRole("button", { name: /^Edit text: LEFT/ });
    const rightBox = await screen.findByRole("button", { name: /^Edit text: RIGHT/ });

    // Clicking the right-hand page opens the inline box on that run (and makes it the
    // active page if a navigation is needed).
    fireEvent.click(rightBox);
    const box = await screen.findByTestId("inline-edit-box");
    expect(box).toBeInTheDocument();
    const input = screen.getByLabelText('Edit "RIGHT" on the page') as HTMLInputElement;
    expect(input.value).toBe("RIGHT");
  });
});
