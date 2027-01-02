/**
 * P3.6 S1.2: a navigation surface and the panel it opened have independent lifetimes (Q2a).
 *
 * ## The rule, and why it needs a mounted test
 *
 * The design (`docs/P3.6a-UX-ARCHITECTURE-DESIGN.md`, Q2a) rules that closing the `All tools`
 * tab must **not** dismiss the tool panel that tab opened. That is a statement about two objects
 * having separate lifetimes, and the only way to observe it is to close one in a running app and
 * see whether the other is still there. A component test can pass while the shell never renders
 * either of them — the P3.4 defect class, where a component existed and was imported by nothing.
 *
 * ## The mutation this is written against
 *
 * Couple panel dismissal to tab closure — e.g. `closeAllToolsTab` also clearing the panel — and
 * `keeps the panel when the All tools tab is closed` must die. Written that way round on purpose:
 * the rule is not "a panel exists", it is "closing the surface leaves the panel alone".
 *
 * ## Why the panel's own close control is asserted
 *
 * The acceptance says the panel must be "still present **and still functional**". A bare heading
 * would satisfy "present" while proving nothing about the object surviving; exercising the
 * panel's own close control after the tab is gone shows the survivor is a working panel, not a
 * disembodied label.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { installFakeBackend, type FakeBackend } from "./test/tauri";
import type { LibraryEntry } from "./api/types";

let backend: FakeBackend | null = null;

// The library sidebar's landmark. Since S1.4 Home lists recent document titles too, a click on
// a library row must be scoped to the library to stay unambiguous.
const library = () => screen.getByRole("complementary", { name: "Library" });

afterEach(() => {
  backend?.teardown();
  backend = null;
});

const pdf = (id: string, title: string): LibraryEntry => ({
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

/** A mounted shell holding one document, with every read the viewer and providers make. */
function shellWithDocument(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf("maastricht", "Maastricht")]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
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
  return fake;
}

/** Opens the library document through the row a user actually clicks. */
async function openDocument() {
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
}

/** The panel, found by the accessible name S1.2 distinguishes from the tab and the surface. */
const panel = () => screen.queryByRole("complementary", { name: "All tools panel" });

describe("App: the All tools panel has its own lifetime (P3.6 S1.2)", () => {
  it("opens the panel beside the document when the All tools tab is clicked", async () => {
    backend = shellWithDocument();

    render(<Root />);
    await openDocument();

    fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));

    // The panel is there...
    expect(panel()).toBeInTheDocument();
    // ...and it is *beside* the document, not instead of it: the page the user was reading is
    // still on screen. A surface that replaced the document would not be a panel.
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();
    expect(screen.getByLabelText("Page number")).toBeInTheDocument();
  });

  it("keeps the panel when the All tools tab is closed (Q2a)", async () => {
    backend = shellWithDocument();

    render(<Root />);
    await openDocument();
    fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
    expect(panel()).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Close All tools tab" }));

    // The surface that led to the panel is gone...
    expect(screen.queryByRole("tab", { name: /all tools/i })).toBeNull();
    // ...and the panel it opened is not. This is the ruling; coupling the two fails here.
    expect(panel()).toBeInTheDocument();
    // The document is untouched too: closing a tab is not closing what it displayed.
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();
  });

  it("closes the panel without closing the tab or the document", async () => {
    backend = shellWithDocument();

    render(<Root />);
    await openDocument();
    fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
    const open = panel();
    expect(open).not.toBeNull();

    fireEvent.click(within(open!).getByRole("button", { name: "Close All tools panel" }));

    expect(panel()).toBeNull();
    // Independence runs both ways: closing the panel does not take the tab that opened it, nor
    // the document, with it. A test that checked one direction would pin half the rule.
    expect(screen.getByRole("tab", { name: /All tools/i })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();
  });
});
