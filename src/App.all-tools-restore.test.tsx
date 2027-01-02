/**
 * P3.7d D-1: closing the `All tools` tab is not a one-way door.
 *
 * ## The defect this stops
 *
 * `setAllToolsOpen` was called in exactly two places — `useState(true)` and
 * `setAllToolsOpen(false)` on close — so nothing ever set it back to `true`. Closing the
 * `All tools` tab therefore removed the *navigation surface* for the rest of the session: the
 * panel could still be opened from Home or the Menu (`openToolsPanel` sets `toolsPanelOpen`),
 * but the tab that is its home could never return, and the catalogue had no route back.
 *
 * This is Q2a's **independent lifetimes** rule applied in one direction only. The panel
 * outliving the tab is correct (S1.2 pins it); the tab being unable to return is the bug.
 * Independence has to hold both ways.
 *
 * ## Why this mounts the application and clicks
 *
 * "The tab comes back" is a statement about what a user sees after pressing a control, so each
 * case drives `Root`, closes the tab the way a user does, and presses the entry point. A
 * source-text check that `setAllToolsOpen(true)` exists would pass against a handler wired to
 * nothing — the P3.4 defect class.
 *
 * ## The mutation each case is written against
 *
 * Make the Home button (or the Menu entry) call only `openToolsPanel` — today's behaviour, which
 * opens the panel but not the tab. The restored-**tab** assertion then dies, while the "panel is
 * open" half would still pass. That is why the tab's presence and its selected state are asserted
 * separately from the panel: a restore that re-opens only the panel must fail here by name.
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

/** A mounted shell with one document and every read the viewer and providers make. */
function shellWithDocument(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => []);
  fake.on("list_form_fields", () => []);
  fake.on("get_document_page_count", () => 3);
  fake.on("get_document_page_render", () => ({
    page: 0,
    width: 612,
    height: 792,
    pngBase64: "",
  }));
  fake.on("compress_availability", () => null);
  return fake;
}

/** The catalogue panel, by the accessible name S1.2 distinguishes from the tab and the surface. */
const panel = () => screen.queryByRole("complementary", { name: "All tools panel" });
/** The `All tools` tab, by role + name so it is the surface and not the panel. */
const tab = () => screen.queryByRole("tab", { name: /all tools/i });

/** Opens the one document through the row a user clicks, then the catalogue tab. */
async function openDocumentAndCatalogue() {
  fireEvent.click(
    await within(screen.getByRole("complementary", { name: "Library" })).findByText("Maastricht"),
  );
  await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
  fireEvent.click(await screen.findByRole("tab", { name: /all tools/i }));
  await waitFor(() => expect(panel()).toBeInTheDocument());
}

describe("P3.7d D-1: the All tools tab can be restored after it is closed", () => {
  it("restores the tab and its panel from the Home button, and the tab is selected", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocumentAndCatalogue();

    // Close the tab. Q2a: the panel stays (S1.2 owns that half), but the navigation surface is
    // now gone. That is the one-way door this row closes.
    fireEvent.click(screen.getByRole("button", { name: "Close All tools tab" }));
    expect(tab()).toBeNull();

    // Go Home and press the entry point a user stranded without the tab would use.
    fireEvent.click(screen.getByRole("tab", { name: "Home" }));
    fireEvent.click(await within(screen.getByRole("region", { name: "Home" })).findByRole(
      "button",
      { name: "All tools" },
    ));

    // The tab is back -- this is the load-bearing assertion the defect fails (today it stays
    // null because nothing sets `allToolsOpen` true again).
    const restored = await screen.findByRole("tab", { name: /all tools/i });
    expect(restored).toBeInTheDocument();
    // "Restored, not inert": it points at the panel that is now open, so it reads as selected.
    expect(restored).toHaveAttribute("aria-selected", "true");
    expect(panel()).toBeInTheDocument();
  });

  it("restores the tab and its panel from the Menu, from a document", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocumentAndCatalogue();

    // Stranded from inside a document: close the tab, leaving the document and the panel.
    fireEvent.click(screen.getByRole("button", { name: "Close All tools tab" }));
    expect(tab()).toBeNull();

    // The Menu is always available (it sits in the toolbar, not in the hideable chrome), so it is
    // the route back from a document whose strip no longer has the catalogue tab.
    fireEvent.click(screen.getByRole("button", { name: "Menu" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "All tools" }));

    const restored = await screen.findByRole("tab", { name: /all tools/i });
    expect(restored).toBeInTheDocument();
    expect(restored).toHaveAttribute("aria-selected", "true");
    expect(panel()).toBeInTheDocument();
  });
});
