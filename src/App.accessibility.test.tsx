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
  await waitFor(() => expect(screen.getByLabelText("Page")).toBeInTheDocument());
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
  });
});
