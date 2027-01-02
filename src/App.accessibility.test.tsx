/**
 * P3.15.1 — the accessibility tags tree, mounted.
 *
 * Reaches the panel the way a user does: All tools -> Accessibility check and tags. The panel
 * reads the document's tag tree, shows role + preview, shows the selected node's role, /Alt
 * and reading position in the details strip, and highlights the node's content on the page.
 * An untagged document says it has no tag tree rather than showing a fabricated one.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { installFakeBackend, type FakeBackend } from "./test/tauri";
import type {
  AccessibilityCheck,
  AccessibilityTree,
  LibraryEntry,
  PageTextRun,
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
  pages: 3,
  format: "pdf",
  path: "/books/maastricht.pdf",
  missing: false,
  addedAt: 1,
  lastOpenedAt: 2,
  encrypted: false,
};

const TAGGED_TREE: AccessibilityTree = {
  hasTree: true,
  root: {
    id: 0,
    role: "Document",
    preview: "Title",
    content: [
      { page: 0, mcid: 0 },
      { page: 0, mcid: 1 },
      { page: 0, mcid: 2 },
    ],
    children: [
      {
        id: 1,
        role: "H1",
        preview: "Title",
        readingPosition: 1,
        content: [{ page: 0, mcid: 0 }],
        children: [],
      },
      {
        id: 2,
        role: "P",
        preview: "Body text",
        readingPosition: 2,
        content: [{ page: 0, mcid: 1 }],
        children: [],
      },
      {
        id: 3,
        role: "Figure",
        alt: "A chart",
        preview: "A chart",
        content: [{ page: 0, mcid: 2 }],
        children: [],
      },
    ],
  },
};

function run(
  opIndex: number,
  text: string,
  mcids: number[],
  rect: [number, number, number, number],
): PageTextRun {
  return {
    runId: { opIndex, operandPath: [0] },
    text,
    operator: "Tj",
    fontKey: "F1",
    fontName: "Helvetica",
    fontSize: 12,
    rect: { x0: rect[0], y0: rect[1], x1: rect[2], y1: rect[3] },
    width: rect[2] - rect[0],
    admissibility: { editable: true, gate: null, message: null },
    pairConfidence: "strong",
    fragmentCount: 1,
    mcids,
  };
}

const RUNS = [
  run(0, "Title", [0], [72, 690, 120, 710]),
  run(1, "Body text", [1], [72, 650, 150, 670]),
  run(2, "Graphic", [2], [72, 610, 150, 630]),
];

function shell(tree: AccessibilityTree, runs: PageTextRun[] = RUNS): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => []);
  fake.on("redact_marks", () => []);
  fake.on("list_form_fields", () => []);
  fake.on("get_document_page_count", () => 3);
  // Rendered at the viewer's default 2x zoom, so the raster really is 2x the page points.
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
  fake.on("get_accessibility_tree", () => tree);
  fake.on("get_page_text_runs", () => runs);
  return fake;
}

const library = () => screen.getByRole("complementary", { name: "Library" });
const grid = () => screen.getByRole("list", { name: "Tool catalogue" });

async function openAccessibilityPanel() {
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
  fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
  fireEvent.click(
    within(grid()).getByRole("button", { name: "Accessibility check and tags" }),
  );
}

describe("P3.15.1 — the accessibility tags tree", () => {
  it("the accessibility panel shows the document's tags tree", async () => {
    backend = shell(TAGGED_TREE);
    render(<Root />);
    await openAccessibilityPanel();

    const tree = await screen.findByRole("tree", { name: "Tags tree" });
    // Role + preview on each node, in the document's own order.
    expect(within(tree).getByRole("button", { name: "Document: Title" })).toBeInTheDocument();
    expect(within(tree).getByRole("button", { name: "H1: Title" })).toBeInTheDocument();
    expect(within(tree).getByRole("button", { name: "P: Body text" })).toBeInTheDocument();
    expect(within(tree).getByRole("button", { name: "Figure: A chart" })).toBeInTheDocument();

    // Selecting the paragraph fills the details strip with its role, absent /Alt and position.
    fireEvent.click(within(tree).getByRole("button", { name: "P: Body text" }));
    const details = await screen.findByTestId("a11y-details");
    expect(details).toHaveTextContent("Role: P");
    expect(details).toHaveTextContent("Alternate text: (none)");
    expect(details).toHaveTextContent("Reading position: 2");

    // Clicking the node highlights its content on the page: only the run whose MCID it owns.
    await waitFor(() =>
      expect(screen.getAllByTestId("a11y-content-box")).toHaveLength(1),
    );
    const box = screen.getByTestId("a11y-content-box");
    // Default zoom is 2x, so the rectangle doubles in the viewer's pixel space.
    expect(box.style.left).toBe("144px");
    expect(box.style.top).toBe("244px");
    expect(box.style.width).toBe("156px");
    expect(box.style.height).toBe("40px");

    // Selecting the figure shows its /Alt and no reading position (it is not a leaf text node).
    fireEvent.click(within(tree).getByRole("button", { name: "Figure: A chart" }));
    const figureDetails = await screen.findByTestId("a11y-details");
    expect(figureDetails).toHaveTextContent("Alternate text: A chart");
    expect(figureDetails).toHaveTextContent("Reading position: —");

    // Collapsing the Document hides its children.
    fireEvent.click(within(tree).getByRole("button", { name: "Collapse Document" }));
    expect(within(tree).queryByRole("button", { name: "P: Body text" })).toBeNull();
    fireEvent.click(within(tree).getByRole("button", { name: "Expand Document" }));
    expect(within(tree).getByRole("button", { name: "P: Body text" })).toBeInTheDocument();
  });

  it("an untagged document says it has no tag tree", async () => {
    backend = shell({ hasTree: false, root: null });
    render(<Root />);
    await openAccessibilityPanel();

    const message = await screen.findByTestId("a11y-no-tree");
    expect(message).toHaveTextContent("This document has no tag tree");
    expect(screen.queryByRole("tree", { name: "Tags tree" })).toBeNull();
    // No tree, no fabricated reading order.
    await waitFor(() =>
      expect(screen.queryByTestId("a11y-reading-order")).toBeNull(),
    );
  });
});

const REORDERED_TREE: AccessibilityTree = {
  hasTree: true,
  root: {
    id: 0,
    role: "Document",
    preview: "Body text",
    content: [
      { page: 0, mcid: 1 },
      { page: 0, mcid: 0 },
      { page: 0, mcid: 2 },
    ],
    children: [
      {
        id: 2,
        role: "P",
        preview: "Body text",
        readingPosition: 1,
        content: [{ page: 0, mcid: 1 }],
        children: [],
      },
      {
        id: 1,
        role: "H1",
        preview: "Title",
        readingPosition: 2,
        content: [{ page: 0, mcid: 0 }],
        children: [],
      },
      {
        id: 3,
        role: "Figure",
        alt: "A chart",
        preview: "A chart",
        content: [{ page: 0, mcid: 2 }],
        children: [],
      },
    ],
  },
};

describe("P3.15.2 — reading order + reorder", () => {
  it("the reading-order overlay numbers the nodes and a move writes a new copy", async () => {
    backend = shell(TAGGED_TREE);
    backend.on("move_reading_order_node", () => ({
      path: "/books/maastricht (edited).pdf",
      tree: REORDERED_TREE,
    }));
    render(<Root />);
    await openAccessibilityPanel();

    // The overlay numbers the leaf text-bearing nodes on the page in the tree's /K order:
    // H1 is 1 and P is 2; the figure carries no reading position and gets no number.
    await waitFor(() =>
      expect(screen.getAllByTestId("a11y-order-badge")).toHaveLength(2),
    );
    const badges = screen.getAllByTestId("a11y-order-badge");
    expect(badges.map((badge) => badge.textContent)).toEqual(["1", "2"]);
    // Each badge sits at the run that carries the node's content, at the viewer's 2x zoom.
    expect(badges[0].style.left).toBe("144px");
    expect(badges[0].style.top).toBe("164px");
    expect(badges[1].style.left).toBe("144px");
    expect(badges[1].style.top).toBe("244px");

    // Selecting the paragraph and moving it up writes a new copy through the backend.
    fireEvent.click(screen.getByRole("button", { name: "P: Body text" }));
    fireEvent.click(screen.getByRole("button", { name: "Move P: Body text up" }));
    await waitFor(() =>
      expect(backend!.callsTo("move_reading_order_node")).toEqual([
        { documentId: "maastricht", nodeId: 2, direction: "up" },
      ]),
    );
    const message = await screen.findByTestId("a11y-reorder-message");
    expect(message).toHaveTextContent("Written to /books/maastricht (edited).pdf");

    // The tree re-read from the copy now shows the paragraph first, numbered 1.
    const details = await screen.findByTestId("a11y-details");
    await waitFor(() => expect(details).toHaveTextContent("Reading position: 1"));
    await waitFor(() => {
      const after = screen.getAllByTestId("a11y-order-badge");
      expect(after.map((badge) => badge.textContent)).toEqual(["1", "2"]);
      expect(after[0].style.top).toBe("244px");
      expect(after[1].style.top).toBe("164px");
    });

    // Alt+Down is the keyboard form of the move button.
    fireEvent.keyDown(document, { key: "ArrowDown", altKey: true });
    await waitFor(() =>
      expect(backend!.callsTo("move_reading_order_node")).toHaveLength(2),
    );
    expect(backend!.callsTo("move_reading_order_node")[1]).toEqual({
      documentId: "maastricht",
      nodeId: 2,
      direction: "down",
    });
  });
});

describe("P3.15.3 — autotag", () => {
  it("autotag writes a structure tree to a new copy and reports what was left", async () => {
    backend = shell({ hasTree: false, root: null });
    backend.on("autotag_document", () => ({
      path: "/books/maastricht (edited).pdf",
      tree: TAGGED_TREE,
      summary: {
        headings: 1,
        paragraphs: 1,
        listItems: 0,
        figures: 1,
        leftUntagged: [
          "1 figure(s) have no alternate text (/Alt) — add it in the panel",
        ],
      },
    }));
    render(<Root />);
    await openAccessibilityPanel();

    expect(await screen.findByTestId("a11y-no-tree")).toHaveTextContent(
      "This document has no tag tree",
    );

    fireEvent.click(screen.getByRole("button", { name: "Autotag" }));
    await waitFor(() =>
      expect(backend!.callsTo("autotag_document")).toEqual([
        { documentId: "maastricht" },
      ]),
    );

    const summary = await screen.findByTestId("a11y-autotag-summary");
    expect(summary).toHaveTextContent("Tagged 1 heading(s), 1 paragraph(s), 0 list item(s), 1 figure(s).");
    expect(summary).toHaveTextContent("Written to /books/maastricht (edited).pdf");
    const left = await screen.findByTestId("a11y-autotag-left");
    expect(left).toHaveTextContent("1 figure(s) have no alternate text (/Alt)");
    expect(summary).toHaveTextContent(
      "Autotag proposes structure; it does not certify this document as accessible.",
    );

    // The returned tree is shown in place of the no-tree state.
    const tree = await screen.findByRole("tree", { name: "Tags tree" });
    expect(within(tree).getByRole("button", { name: "H1: Title" })).toBeInTheDocument();
    expect(within(tree).getByRole("button", { name: "Figure: A chart" })).toBeInTheDocument();
    expect(screen.queryByTestId("a11y-no-tree")).toBeNull();
  });
});

const CHECK_WITH_FINDINGS: AccessibilityCheck = {
  lang: null,
  title: null,
  findings: [
    {
      code: "NO_LANG",
      severity: "error",
      page: null,
      object: "Catalog",
      message:
        "The document declares no language (/Lang); a screen reader does not know how to pronounce its text.",
    },
    {
      code: "NO_ALT",
      severity: "error",
      page: 0,
      object: "Figure: A chart",
      message:
        "A figure has no alternate text (/Alt); a screen reader cannot describe its content.",
    },
  ],
  notChecked: [
    {
      code: "CONTRAST",
      message: "Contrast is not checked: DocuPro does not assess colour contrast.",
    },
  ],
};

describe("P3.15.4 — the checker, the report, and the pending edits", () => {
  it("the checker lists its findings and the report is written", async () => {
    backend = shell(TAGGED_TREE);
    backend.on("check_accessibility", () => CHECK_WITH_FINDINGS);
    backend.on("export_accessibility_report", () => ({
      path: "/books/maastricht accessibility report.html",
    }));
    render(<Root />);
    await openAccessibilityPanel();

    // The checker runs on demand: nothing is checked merely because the panel opened.
    expect(backend.callsTo("check_accessibility")).toEqual([]);

    fireEvent.click(screen.getByRole("button", { name: "Check" }));
    await waitFor(() =>
      expect(backend!.callsTo("check_accessibility")).toEqual([
        { documentId: "maastricht" },
      ]),
    );
    const findings = await screen.findByTestId("a11y-findings");
    expect(findings).toHaveTextContent("NO_LANG");
    expect(findings).toHaveTextContent("Catalog");
    expect(findings).toHaveTextContent("NO_ALT");
    expect(findings).toHaveTextContent("page 1");
    expect(findings).toHaveTextContent("Figure: A chart");

    // "Not checked" is listed as a finding about the checker, not a pass.
    const notChecked = await screen.findByTestId("a11y-not-checked");
    expect(notChecked).toHaveTextContent("Not checked");
    expect(notChecked).toHaveTextContent("CONTRAST");
    expect(notChecked).toHaveTextContent("Contrast is not checked");

    fireEvent.click(screen.getByRole("button", { name: "Export report" }));
    await waitFor(() =>
      expect(backend!.callsTo("export_accessibility_report")).toEqual([
        { documentId: "maastricht" },
      ]),
    );
    expect(await screen.findByTestId("a11y-report-path")).toHaveTextContent(
      "Report written to /books/maastricht accessibility report.html",
    );
  });

  it("saves the pending language, title and alt edits in one new copy", async () => {
    backend = shell(TAGGED_TREE);
    backend.on("check_accessibility", () => CHECK_WITH_FINDINGS);
    backend.on("save_accessibility_changes", () => ({
      path: "/books/maastricht (edited).pdf",
      tree: TAGGED_TREE,
      check: {
        lang: "en-US",
        title: "Maastricht guide",
        findings: [],
        notChecked: CHECK_WITH_FINDINGS.notChecked,
      },
    }));
    render(<Root />);
    await openAccessibilityPanel();

    fireEvent.click(screen.getByRole("button", { name: "Check" }));
    await screen.findByTestId("a11y-findings");
    fireEvent.change(screen.getByLabelText("Document language"), {
      target: { value: "en-US" },
    });
    fireEvent.change(screen.getByLabelText("Document title"), {
      target: { value: "Maastricht guide" },
    });
    fireEvent.click(
      within(screen.getByRole("tree", { name: "Tags tree" })).getByRole("button", {
        name: "Figure: A chart",
      }),
    );
    fireEvent.change(screen.getByLabelText("Alternate text for Figure"), {
      target: { value: "A chart of the city" },
    });

    fireEvent.click(
      screen.getByRole("button", { name: "Save accessibility changes" }),
    );
    await waitFor(() =>
      expect(backend!.callsTo("save_accessibility_changes")).toEqual([
        {
          documentId: "maastricht",
          changes: {
            lang: "en-US",
            title: "Maastricht guide",
            alt: [{ nodeId: 3, alt: "A chart of the city" }],
          },
        },
      ]),
    );
    expect(await screen.findByTestId("a11y-save-message")).toHaveTextContent(
      "Written to /books/maastricht (edited).pdf",
    );
    // After the save the returned check clears the findings.
    expect(await screen.findByTestId("a11y-findings")).toHaveTextContent(
      "No findings from DocuPro's checks.",
    );
  });
});
