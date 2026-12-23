/**
 * P3.10.1: the viewer's layout model.
 *
 * ## What this asserts, and why it is mounted
 *
 * The design (`docs/P3.10-view-modes-DESIGN.md`, D3, D6, D15) puts the layout choice in the View
 * menu ("Page layout"), persisted app-wide as `reading.layout`, owned locally by `ViewerPane` and
 * exposed on `ViewerHandle` like zoom. These tests mount the real application and reach the layout
 * the way a user does: open the menu, choose "Continuous" / "Facing".
 *
 * The viewer carries `data-layout` so the mounted test can read the chosen layout off the page
 * column without depending on how the strip is drawn (P3.10.2, P3.10.4).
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

const library = () => screen.getByRole("complementary", { name: "Library" });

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

/** A mounted shell holding one document, with a real persisted app-state map. */
function shellWithDocument(stored: Record<string, string | null> = {}): {
  fake: FakeBackend;
  state: Record<string, string | null>;
} {
  const state = stored;
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf]);
  fake.on("get_app_state", (args) => {
    const { key } = args as { key: string };
    return state[key] ?? null;
  });
  fake.on("set_app_state", (args) => {
    const { key, value } = args as { key: string; value: string };
    state[key] = value;
    return null;
  });
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => []);
  fake.on("list_form_fields", () => []);
  fake.on("redact_marks", () => []);
  fake.on("get_document_page_count", () => 3);
  fake.on("get_document_page_render", () => ({
    page: 0,
    width: 612,
    height: 792,
    pngBase64: "",
  }));
  fake.on("compress_availability", () => null);
  return { fake, state };
}

async function openDocument() {
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() => expect(screen.getByLabelText("Page")).toBeInTheDocument());
}

function openMenu() {
  fireEvent.click(screen.getByRole("button", { name: "☰ Menu" }));
}

function viewerRoot(): HTMLElement {
  const viewer = document.querySelector(".viewer");
  expect(viewer, "the viewer column must be mounted").not.toBeNull();
  return viewer as HTMLElement;
}

describe("P3.10.1: the viewer's layout model", () => {
  it("switches layout from the View menu while keeping the document and current page", async () => {
    const { fake } = shellWithDocument();
    backend = fake;
    render(<Root />);
    await openDocument();

    // Turn to page 2 before changing the layout.
    fireEvent.click(screen.getByRole("button", { name: "Next page" }));
    await waitFor(() => expect(screen.getByText("2 / 3")).toBeInTheDocument());

    openMenu();
    expect(screen.getByText("Page layout")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("menuitem", { name: "Continuous" }));

    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-layout", "continuous"));
    // Same document, same current page.
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();
    expect(screen.getByText("2 / 3")).toBeInTheDocument();

    // The menu reads the choice back as pressed.
    openMenu();
    expect(screen.getByRole("menuitem", { name: "Continuous" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(screen.getByRole("menuitem", { name: "Single" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
  });

  it("reads the chosen layout back on the next launch", async () => {
    const { fake, state } = shellWithDocument();
    backend = fake;
    const first = render(<Root />);
    await openDocument();

    // Default is single page (D11).
    expect(viewerRoot()).toHaveAttribute("data-layout", "single");

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Facing" }));
    await waitFor(() => expect(state["reading.layout"]).toBe("facing"));
    first.unmount();

    // A fresh launch against the same persisted row.
    render(<Root />);
    await openDocument();
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-layout", "facing"));

    openMenu();
    expect(screen.getByRole("menuitem", { name: "Facing" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });
});
