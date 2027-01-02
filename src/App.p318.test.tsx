/**
 * P3.18 — interface review fixes (docs/P3.18-UX-REVIEW-FIXES-DESIGN.md).
 *
 * One mounted suite for the shell-level rows: the pane defaults and their launchers (P3.18.1
 * D3-D5) plus the rows that land on the same fake backend as they are added.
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

const doc = (id: string, title: string): LibraryEntry => ({
  id,
  title,
  author: null,
  pages: 3,
  format: "pdf",
  path: `/books/${id}.pdf`,
  missing: false,
  addedAt: 1,
  lastOpenedAt: 2,
  encrypted: false,
});

const savedNote: Annotation = makeAnnotation({
  id: "ann-note",
  documentId: "annotated",
  page: 0,
  kind: "note",
  data: JSON.stringify({ v: 1, x: 72, y: 600, text: "A note" }),
  text: "A note",
});

/** Two documents: `annotated` carries one saved note, `plain` none. */
function shell(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [doc("plain", "Plain"), doc("annotated", "Annotated")]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", (args) =>
    args.documentId === "annotated" ? [{ ...savedNote }] : [],
  );
  fake.on("list_form_fields", () => []);
  fake.on("redact_marks", () => []);
  fake.on("get_index_status", () => null);
  fake.on("get_index_trace_path", () => "");
  fake.on("get_page_text_runs", () => []);
  fake.on("get_document_page_count", () => 3);
  fake.on("get_document_page_render", () => ({
    page: 0,
    width: 612,
    height: 792,
    pngBase64: "",
  }));
  return fake;
}

const library = () => screen.getByRole("complementary", { name: "Library" });
const searchColumn = () => screen.queryByRole("complementary", { name: "Search" });
const workspace = () => document.querySelector(".workspace") as HTMLElement;

async function openDocument(title: string) {
  fireEvent.click(await within(library()).findByText(title));
  await waitFor(() =>
    expect(screen.getByRole("heading", { name: title })).toBeInTheDocument(),
  );
}

function openMenu() {
  fireEvent.click(screen.getByRole("button", { name: "Menu" }));
}

describe("P3.18.1 — Search is closed by default and its launchers open and focus it", () => {
  it("starts closed and Ctrl+F opens the column with its input focused", async () => {
    backend = shell();
    render(<Root />);
    expect(searchColumn()).toBeNull();

    fireEvent.keyDown(window, { key: "f", ctrlKey: true });

    const box = await screen.findByRole("searchbox");
    expect(box).toHaveFocus();
    expect(searchColumn()).not.toBeNull();
  });

  it("Ctrl+F restores hidden side panels so the column it opens is visible", async () => {
    backend = shell();
    render(<Root />);
    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Hide side panels" }));
    expect(workspace().classList.contains("chrome-hidden")).toBe(true);

    fireEvent.keyDown(window, { key: "f", ctrlKey: true });

    await screen.findByRole("searchbox");
    expect(workspace().classList.contains("chrome-hidden")).toBe(false);
  });

  it("View > Find text opens and focuses the Search column", async () => {
    backend = shell();
    render(<Root />);
    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: /Find text/ }));
    const box = await screen.findByRole("searchbox");
    expect(box).toHaveFocus();
  });
});

describe("P3.18.1 — Comments opens only for a document that has annotations", () => {
  it("stays closed on a document with none and opens on one with a saved note", async () => {
    backend = shell();
    render(<Root />);
    await openDocument("Plain");
    await waitFor(() =>
      expect(screen.getByRole("heading", { name: "Plain" })).toBeInTheDocument(),
    );
    expect(screen.queryByRole("region", { name: "Comments" })).toBeNull();

    await openDocument("Annotated");
    expect(await screen.findByRole("region", { name: "Comments" })).toBeInTheDocument();
  });

  it("a manual close sticks when the user comes back to the document in the same session", async () => {
    backend = shell();
    render(<Root />);
    await openDocument("Annotated");
    const pane = await screen.findByRole("region", { name: "Comments" });
    fireEvent.click(within(pane).getByRole("button", { name: "Close Comments" }));
    expect(screen.queryByRole("region", { name: "Comments" })).toBeNull();

    await openDocument("Plain");
    await openDocument("Annotated");
    // Give the annotation read a beat to settle; the dismissed document must not reopen.
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(screen.queryByRole("region", { name: "Comments" })).toBeNull();

    // The View menu is still the explicit route back.
    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: /Show comments pane/ }));
    expect(screen.getByRole("region", { name: "Comments" })).toBeInTheDocument();
  });
});

describe("P3.18.2 — action hierarchy", () => {
  it("styles Save as primary, Overwrite as danger-outline after a divider, and hides idle form-save", async () => {
    backend = shell();
    render(<Root />);
    await openDocument("Plain");

    const save = screen.getByRole("button", { name: "Save edits…" });
    const overwrite = screen.getByRole("button", { name: "Overwrite original…" });
    expect(save.className).toContain("primary");
    expect(overwrite.className).toContain("danger-outline");
    const divider = document.querySelector(".editor-actions-divider");
    expect(divider).not.toBeNull();
    expect(save.compareDocumentPosition(divider!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(divider!.compareDocumentPosition(overwrite) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();

    // P3.18.2 D6: with no pending form fills there is no permanently disabled save button.
    expect(screen.queryByRole("button", { name: "Save form edits" })).toBeNull();
  });
});

describe("P3.18.3 — one SVG icon family", () => {
  it("renders toolbar and rail controls with decorative inline SVG instead of glyph text", async () => {
    backend = shell();
    render(<Root />);
    await openDocument("Plain");

    const menu = screen.getByRole("button", { name: "Menu" });
    expect(menu.querySelector("svg")).not.toBeNull();
    expect(menu.textContent).not.toContain("☰");

    const select = screen.getByRole("button", { name: "Select" });
    expect(select.querySelector("svg")).not.toBeNull();
    expect(select.textContent).toBe("");
    // Decorative: the accessible name lives on the button, not on the icon.
    expect(select.querySelector("svg")?.getAttribute("aria-hidden")).toBe("true");

    const close = screen.getByRole("button", { name: "Close Library" });
    expect(close.querySelector("svg")).not.toBeNull();
    expect(close.textContent).not.toContain("✕");
  });
});

describe("P3.18.5 — the document header", () => {
  it("tucks Author, Format and Path behind a closed Details disclosure and keeps the title", async () => {
    backend = shell();
    render(<Root />);
    await openDocument("Plain");

    expect(screen.getByRole("heading", { name: "Plain" })).toBeInTheDocument();
    const details = screen.getByText("Details").closest("details") as HTMLDetailsElement | null;
    expect(details, "Author/Format/Path sit behind a Details disclosure").not.toBeNull();
    expect(details!.open).toBe(false);
    expect(within(details!).getByText("Author")).toBeInTheDocument();
    expect(within(details!).getByText("Format")).toBeInTheDocument();
    expect(within(details!).getByText("Path")).toBeInTheDocument();
    expect(within(details!).getByText("/books/plain.pdf")).toBeInTheDocument();
  });

  it("merges the page indicator into one editable page number between prev and next", async () => {
    backend = shell();
    render(<Root />);
    await openDocument("Plain");

    const input = screen.getByLabelText("Page number") as HTMLInputElement;
    expect(input).toHaveValue(1);
    expect(input).toHaveAttribute("min", "1");
    expect(input).toHaveAttribute("max", "3");
    expect(screen.getByRole("button", { name: "Previous page" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Next page" })).toBeInTheDocument();

    fireEvent.change(input, { target: { value: "9" } });
    expect(input).toHaveValue(3);
    fireEvent.change(input, { target: { value: "2" } });
    expect(input).toHaveValue(2);
  });

  it("has exactly one Zoom combobox and no Page field in the editor action row", async () => {
    backend = shell();
    render(<Root />);
    await openDocument("Plain");

    expect(screen.getAllByRole("combobox", { name: "Zoom" })).toHaveLength(1);
    const actions = screen.getByRole("group", { name: "Document actions" });
    expect(within(actions).queryByLabelText(/Page/)).toBeNull();
  });
});

describe("P3.18.1 — the Library is collapsible and returns from the View menu", () => {
  it("closes from its own control and reopens from View > Show library pane", async () => {
    backend = shell();
    render(<Root />);

    fireEvent.click(screen.getByRole("button", { name: "Close Library" }));
    expect(screen.queryByRole("complementary", { name: "Library" })).toBeNull();

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Show library pane" }));
    expect(screen.getByRole("complementary", { name: "Library" })).toBeInTheDocument();
  });
});
