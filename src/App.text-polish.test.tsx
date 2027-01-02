/**
 * P3.13.1: in-refusal alternatives on the text-edit width refusal.
 *
 * Mounted-App tests: the alternatives are reached the way a user reaches them — All tools ->
 * Edit text -> pick a run -> apply a replacement that does not fit — and the chosen route is
 * re-issued through the real `edit_page_text` command. The refusal stays honest: a choice that
 * still does not fit refuses again, and an alternative below the readable floor is not offered.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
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
const grid = () => screen.getByRole("list", { name: "Tool catalogue" });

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
    width: 612,
    height: 792,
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

async function openTextEdit() {
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
  fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
  fireEvent.click(within(grid()).getByRole("button", { name: "Edit text" }));
  fireEvent.click(await screen.findByRole("button", { name: "Edit text on this page" }));
  const list = await screen.findByRole("list", { name: "Text runs on this page" });
  fireEvent.click(within(list).getByRole("button", { name: /^ALPHA/ }));
  const field = await screen.findByLabelText('Edit "ALPHA" on the page');
  fireEvent.change(field, { target: { value: "ALPHABETIC" } });
  return field;
}

function refusal(message: string, alternatives?: Record<string, unknown>) {
  return {
    code: "TEXT_RUN_NOT_EDITABLE",
    message,
    ...(alternatives ? { alternatives } : {}),
  };
}

const REFUSAL =
  "the replacement needs 41.3pt, available 38.7pt; you can shrink the replacement to 94%, " +
  "reduce the font size to 22.5pt, extend onto the following line; or select a narrower " +
  "range, or use the annotation tools to add a note (gate: fits-width)";

describe("P3.13.1 — in-refusal alternatives", () => {
  it("offers the ways forward on a refusal and applies the chosen shrink", async () => {
    const fake = shellWithDocument();
    backend = fake;
    let edits = 0;
    fake.on("edit_page_text", () => {
      edits += 1;
      if (edits === 1) {
        throw refusal(REFUSAL, {
          shrinkPercent: 93.7,
          fontSize: 22.5,
          followingLine: true,
        });
      }
      return {
        path: "/books/maastricht (edited 1).pdf",
        inverse: { page: 0, opIndex: 3, operandPath: [0], oldBytes: [65], newBytes: [66] },
        text: "ALPHABETIC",
      };
    });

    render(<Root />);
    await openTextEdit();
    fireEvent.click(screen.getByRole("button", { name: "Commit text edit" }));

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toBe(REFUSAL);
    const alternatives = screen.getByRole("group", {
      name: "Ways to make the replacement fit",
    });
    expect(
      within(alternatives).getByRole("button", { name: "Shrink the replacement to 94%" }),
    ).toBeTruthy();
    expect(
      within(alternatives).getByRole("button", { name: "Reduce the font size to 22.5pt" }),
    ).toBeTruthy();
    expect(
      within(alternatives).getByRole("button", { name: "Extend onto the following line" }),
    ).toBeTruthy();

    fireEvent.click(
      within(alternatives).getByRole("button", { name: "Shrink the replacement to 94%" }),
    );
    await waitFor(() => expect(fake.callsTo("edit_page_text")).toHaveLength(2));
    expect(fake.callsTo("edit_page_text")[0]!.fit).toBeNull();
    expect(fake.callsTo("edit_page_text")[1]!.fit).toBe("shrink");
    expect(await screen.findByText(/maastricht \(edited 1\)\.pdf/)).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("applies a reduced font size through the same refusal", async () => {
    const fake = shellWithDocument();
    backend = fake;
    let edits = 0;
    fake.on("edit_page_text", () => {
      edits += 1;
      if (edits === 1) {
        throw refusal(REFUSAL, {
          shrinkPercent: 93.7,
          fontSize: 22.5,
          followingLine: false,
        });
      }
      return {
        path: "/books/maastricht (edited 2).pdf",
        inverse: { page: 0, opIndex: 3, operandPath: [0], oldBytes: [65], newBytes: [66] },
        text: "ALPHABETIC",
      };
    });

    render(<Root />);
    await openTextEdit();
    fireEvent.click(screen.getByRole("button", { name: "Commit text edit" }));

    const alternatives = await screen.findByRole("group", {
      name: "Ways to make the replacement fit",
    });
    fireEvent.click(
      within(alternatives).getByRole("button", { name: "Reduce the font size to 22.5pt" }),
    );
    await waitFor(() => expect(fake.callsTo("edit_page_text")).toHaveLength(2));
    expect(fake.callsTo("edit_page_text")[1]!.fit).toBe("font-size");
    expect(await screen.findByText(/maastricht \(edited 2\)\.pdf/)).toBeTruthy();
  });

  it("extends the replacement onto the following line when chosen", async () => {
    const fake = shellWithDocument();
    backend = fake;
    let edits = 0;
    fake.on("edit_page_text", () => {
      edits += 1;
      if (edits === 1) {
        throw refusal(REFUSAL, {
          shrinkPercent: 93.7,
          fontSize: 22.5,
          followingLine: true,
        });
      }
      return {
        path: "/books/maastricht (extended).pdf",
        inverse: { page: 0, opIndex: 3, operandPath: [0], oldBytes: [65], newBytes: [66] },
        text: "ALPHABETIC",
      };
    });

    render(<Root />);
    await openTextEdit();
    fireEvent.click(screen.getByRole("button", { name: "Commit text edit" }));

    const alternatives = await screen.findByRole("group", {
      name: "Ways to make the replacement fit",
    });
    const extend = within(alternatives).getByRole("button", {
      name: "Extend onto the following line",
    });
    expect((extend as HTMLButtonElement).disabled).toBe(false);

    fireEvent.click(extend);
    await waitFor(() => expect(fake.callsTo("edit_page_text")).toHaveLength(2));
    expect(fake.callsTo("edit_page_text")[1]!.fit).toBe("extend");
    expect(await screen.findByText(/maastricht \(extended\)\.pdf/)).toBeTruthy();
  });

  it("refuses honestly when the chosen fit is still too wide, and omits extend without a line", async () => {
    const fake = shellWithDocument();
    backend = fake;
    const STILL_TOO_WIDE =
      "the replacement needs 100.0pt, available 10.0pt; select a narrower range, or use " +
      "the annotation tools to add a note (gate: fits-width)";
    let edits = 0;
    fake.on("edit_page_text", () => {
      edits += 1;
      if (edits === 1) {
        throw refusal(REFUSAL, {
          shrinkPercent: 80,
          fontSize: 19.2,
          followingLine: false,
        });
      }
      throw refusal(STILL_TOO_WIDE);
    });

    render(<Root />);
    await openTextEdit();
    fireEvent.click(screen.getByRole("button", { name: "Commit text edit" }));

    const alternatives = await screen.findByRole("group", {
      name: "Ways to make the replacement fit",
    });
    expect(
      within(alternatives).queryByRole("button", { name: "Extend onto the following line" }),
    ).toBeNull();

    fireEvent.click(
      within(alternatives).getByRole("button", { name: "Shrink the replacement to 80%" }),
    );
    await waitFor(() => expect(fake.callsTo("edit_page_text")).toHaveLength(2));
    expect(fake.callsTo("edit_page_text")[1]!.fit).toBe("shrink");

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toBe(STILL_TOO_WIDE);
    expect(screen.queryByRole("group", { name: "Ways to make the replacement fit" })).toBeNull();
    expect(screen.queryByText(/Saved to|edited/)).toBeNull();
  });

  it("offers the ways forward on a merged run and carries its fragments into the chosen fit", async () => {
    const headFragment: PageTextRun = {
      ...run,
      runId: { opIndex: 3, operandPath: [0] },
      text: "AL",
      fragmentCount: 1,
    };
    const tailFragment: PageTextRun = {
      ...run,
      runId: { opIndex: 4, operandPath: [0] },
      text: "PHA ",
      fragmentCount: 1,
    };
    const merged: PageTextRun = {
      ...run,
      text: "ALPHA",
      fragmentCount: 2,
      fragments: [headFragment, tailFragment],
    };
    const fake = shellWithDocument([merged]);
    backend = fake;
    const MERGED_SHAPE =
      "the chosen fit cannot apply: the merged run shares its showing operation with text " +
      "that was not selected, so scaling it would change that text too; select a narrower " +
      "range, or use the annotation tools to add a note (gate: fits-width)";
    let edits = 0;
    fake.on("edit_page_text", () => {
      edits += 1;
      if (edits === 1) {
        throw refusal(REFUSAL, {
          shrinkPercent: 93.7,
          fontSize: 22.5,
          followingLine: true,
        });
      }
      throw refusal(MERGED_SHAPE);
    });

    render(<Root />);
    fireEvent.click(await within(library()).findByText("Maastricht"));
    await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
    fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
    fireEvent.click(within(grid()).getByRole("button", { name: "Edit text" }));
    fireEvent.click(await screen.findByRole("button", { name: "Edit text on this page" }));
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    expect(within(list).getByText(/combines 2 fragments/)).toBeTruthy();
    fireEvent.click(within(list).getByRole("button", { name: /^ALPHA/ }));
    const field = await screen.findByLabelText('Edit "ALPHA" on the page');
    fireEvent.change(field, { target: { value: "ALPHABETIC" } });
    fireEvent.click(screen.getByRole("button", { name: "Commit text edit" }));

    const alternatives = await screen.findByRole("group", {
      name: "Ways to make the replacement fit",
    });
    fireEvent.click(
      within(alternatives).getByRole("button", { name: "Shrink the replacement to 94%" }),
    );
    await waitFor(() => expect(fake.callsTo("edit_page_text")).toHaveLength(2));
    const calls = fake.callsTo("edit_page_text");
    expect(calls[1]!.fit).toBe("shrink");
    expect(calls[1]!.fragments).toEqual([
      { runId: tailFragment.runId, text: "PHA " },
    ]);

    // The merged-shape refusal is its own sentence, so the button no longer looks inert by
    // repeating the original refusal verbatim, and the stale alternatives group is gone.
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toBe(MERGED_SHAPE);
    expect(alert.textContent).not.toBe(REFUSAL);
    expect(screen.queryByRole("group", { name: "Ways to make the replacement fit" })).toBeNull();
  });

  it("copies the typed replacement from the refusal message", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    });
    const fake = shellWithDocument();
    backend = fake;
    fake.on("edit_page_text", () => {
      throw refusal(REFUSAL, {
        shrinkPercent: 93.7,
        fontSize: 22.5,
        followingLine: true,
      });
    });

    render(<Root />);
    await openTextEdit();
    fireEvent.click(screen.getByRole("button", { name: "Commit text edit" }));

    await screen.findByRole("alert");
    fireEvent.click(screen.getByRole("button", { name: "Copy replacement" }));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith("ALPHABETIC"));
    expect(
      await screen.findByRole("status", { name: "Copy result" }),
    ).toHaveTextContent("Copied the replacement.");
  });
});
