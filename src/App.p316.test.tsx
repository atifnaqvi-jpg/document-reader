/**
 * P3.16.1 — the PDF/A and standards check dialog, mounted.
 *
 * Reaches the dialog the way a user does: Menu -> PDF/A and standards check. The dialog says
 * it is DocuPro's own check, runs the check on demand, saves a PDF/A-2b copy naming what was
 * dropped, and exports the self-contained report. The Reachability row in the design note names
 * exactly this test.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { installFakeBackend, type FakeBackend } from "./test/tauri";
import type {
  LibraryEntry,
  PdfaCheck,
  PdfaOutcome,
  PrintCommentsOutcome,
} from "./api/types";

let backend: FakeBackend | null = null;

afterEach(() => {
  backend?.teardown();
  backend = null;
});

const pdf: LibraryEntry = {
  id: "maastricht",
  title: "Maastricht",
  author: null,
  pages: 1,
  format: "pdf",
  path: "/books/maastricht.pdf",
  missing: false,
  addedAt: 1,
  lastOpenedAt: 2,
  encrypted: false,
};

const CHECK: PdfaCheck = {
  standard: "PDF/A-2b",
  findings: [
    {
      code: "PDFA_XMP",
      object: "Catalog /Metadata",
      message: "The document has no XMP /Metadata stream identifying PDF/A-2b.",
    },
  ],
  notChecked: [
    {
      code: "FONT_EMBEDDING",
      message: "Font embedding is not checked: DocuPro does not verify every font is embedded.",
    },
  ],
};

const OUTCOME: PdfaOutcome = {
  path: "/books/maastricht (edited 1).pdf",
  standard: "PDF/A-2b",
  dropped: ["JavaScript", "/NeedAppearances"],
  check: { standard: "PDF/A-2b", findings: [], notChecked: CHECK.notChecked },
};

const PRINT_OUTCOME: PrintCommentsOutcome = {
  path: "/books/maastricht (edited 1).pdf",
  comments: 2,
  summaryPages: 1,
};

function shell(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => []);
  fake.on("redact_marks", () => []);
  fake.on("list_form_fields", () => []);
  fake.on("get_document_page_count", () => 1);
  fake.on("get_document_page_render", (args) => ({
    page: args.page as number,
    width: 1224,
    height: 1584,
    pngBase64: "",
  }));
  fake.on("compress_availability", () => null);
  fake.on("signature_badge", () => ({
    badge: "unsigned",
    lines: ["this document carries no signature"],
    isGreen: false,
    certificationLevel: null,
  }));
  fake.on("get_accessibility_tree", () => ({ hasTree: false, root: null }));
  fake.on("get_page_text_runs", () => []);
  fake.on("check_pdfa", () => CHECK);
  fake.on("save_pdfa_copy", () => OUTCOME);
  fake.on("export_pdfa_report", () => ({
    path: "/books/maastricht PDFA report.html",
  }));
  fake.on("print_comments", () => PRINT_OUTCOME);
  return fake;
}

describe("P3.16.1 — the PDF/A and standards check", () => {
  it("the pdfa dialog saves a copy, checks the document and exports its report", async () => {
    backend = shell();
    render(<Root />);

    fireEvent.click(
      await within(screen.getByRole("complementary", { name: "Library" })).findByText(
        "Maastricht",
      ),
    );
    await waitFor(() => expect(screen.getByLabelText("Page")).toBeInTheDocument());

    fireEvent.click(screen.getByRole("button", { name: "☰ Menu" }));
    fireEvent.click(
      screen.getByRole("menuitem", { name: "PDF/A and standards check" }),
    );

    const dialog = await screen.findByRole("dialog", {
      name: "PDF/A and standards check",
    });
    // The limits sentence is part of the contract, in words.
    expect(
      within(dialog).getByText(
        /These are DocuPro's own checks, not veraPDF and not a certification\./,
      ),
    ).toBeInTheDocument();
    // The check runs on demand, not merely because the dialog opened.
    expect(backend.callsTo("check_pdfa")).toEqual([]);

    fireEvent.click(
      within(dialog).getByRole("button", { name: "Check current document" }),
    );
    await waitFor(() =>
      expect(backend!.callsTo("check_pdfa")).toEqual([
        { documentId: "maastricht" },
      ]),
    );
    const findings = await screen.findByTestId("pdfa-findings");
    expect(findings).toHaveTextContent("PDFA_XMP");
    expect(findings).toHaveTextContent("Catalog /Metadata");
    const notChecked = await screen.findByTestId("pdfa-not-checked");
    expect(notChecked).toHaveTextContent("FONT_EMBEDDING");
    expect(notChecked).toHaveTextContent("Not checked");

    fireEvent.click(
      within(dialog).getByRole("button", { name: "Save as PDF/A-2b copy" }),
    );
    await waitFor(() =>
      expect(backend!.callsTo("save_pdfa_copy")).toEqual([
        { documentId: "maastricht" },
      ]),
    );
    const outcome = await screen.findByTestId("pdfa-save-outcome");
    expect(outcome).toHaveTextContent("Written to /books/maastricht (edited 1).pdf");
    expect(outcome).toHaveTextContent("PDF/A-2b");
    expect(outcome).toHaveTextContent("JavaScript");

    fireEvent.click(within(dialog).getByRole("button", { name: "Export report" }));
    await waitFor(() =>
      expect(backend!.callsTo("export_pdfa_report")).toEqual([
        { documentId: "maastricht" },
      ]),
    );
    const report = await screen.findByTestId("pdfa-report-outcome");
    expect(report).toHaveTextContent(
      "Report written to /books/maastricht PDFA report.html",
    );

    fireEvent.click(
      within(dialog).getByRole("button", {
        name: "Close PDF/A and standards check",
      }),
    );
    expect(
      screen.queryByRole("dialog", { name: "PDF/A and standards check" }),
    ).toBeNull();
  });
});

describe("P3.16.2 — comment summaries and the OS print verb", () => {
  it("printing writes a comment-summary copy and opens the print verb", async () => {
    backend = shell();
    render(<Root />);

    fireEvent.click(
      await within(screen.getByRole("complementary", { name: "Library" })).findByText(
        "Maastricht",
      ),
    );
    await waitFor(() => expect(screen.getByLabelText("Page")).toBeInTheDocument());

    fireEvent.click(screen.getByRole("button", { name: "☰ Menu" }));
    fireEvent.click(
      screen.getByRole("menuitem", { name: "Print comment summaries" }),
    );
    await waitFor(() =>
      expect(backend!.callsTo("print_comments")).toEqual([
        { documentId: "maastricht" },
      ]),
    );

    const outcome = await screen.findByTestId("print-outcome");
    expect(outcome).toHaveTextContent(
      "Written to /books/maastricht (edited 1).pdf",
    );
    expect(outcome).toHaveTextContent("2 comments on 1 summary page");

    fireEvent.click(
      screen.getByRole("button", { name: "Close print comment summaries" }),
    );
    expect(screen.queryByTestId("print-outcome")).toBeNull();
  });
});
