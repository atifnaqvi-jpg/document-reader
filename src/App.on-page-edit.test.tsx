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

function shellWithDocument(runs: PageTextRun[] = [run]): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => []);
  fake.on("redact_marks", () => []);
  fake.on("list_form_fields", () => []);
  fake.on("get_page_text_runs", () => runs);
  fake.on("get_document_page_count", () => 3);
  fake.on("get_document_page_render", () => ({
    page: 0,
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
  await waitFor(() => expect(screen.getByLabelText("Page")).toBeInTheDocument());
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
