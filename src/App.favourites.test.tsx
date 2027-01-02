/**
 * P3.6 S1.3: the favourite toggle lives *inside the document tab*, and only there.
 *
 * ## What this asserts, and why it is mounted
 *
 * The design (`docs/P3.6a-UX-ARCHITECTURE-DESIGN.md` §2, shot 08) puts a favourite control in the
 * document tab. That is a statement about a control a user can click in a running shell, not about
 * a component that exists -- the P3.4 defect class, where a surface was built and imported by
 * nothing. So the test mounts `Root`, opens documents through the library rows a user clicks, and
 * asks the accessibility tree what is there.
 *
 * The star's accessible name is stable (`Favourite LEA`) and its state is `aria-pressed`, so the
 * test can ask *"is this one favourited"* without the query breaking every time the state flips.
 * The glyph is `aria-hidden`: it is decoration, and a test keyed on a character would pass for a
 * star that was drawn but not wired.
 *
 * ## The mutations this is written against
 *
 * 1. Render the star on every tab, not only document tabs → `puts the toggle only in document
 *    tabs` dies.
 * 2. Let the star's click bubble → clicking it also selects the tab, and `does not switch or close`
 *    dies.
 * 3. Share one favourite across all documents → the independence case dies.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { installFakeBackend, type FakeBackend } from "./test/tauri";
import { FAVOURITES_KEY } from "./state/favourites";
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

/**
 * A mounted shell holding two documents. `stored` is the raw `get_app_state` answer for the
 * favourites key, so a test can seed a read-back without touching any other key.
 */
function shellWithTwoDocuments(stored: string | null = null): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf("lea", "LEA"), pdf("maastricht", "Maastricht")]);
  fake.on("get_app_state", (args: unknown) => {
    const { key } = args as { key: string };
    return key === FAVOURITES_KEY ? stored : null;
  });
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

/** Opens both documents through the rows a user actually clicks. */
async function openBothDocuments() {
  fireEvent.click(await within(library()).findByText("LEA"));
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
}

/** The favourite control inside one document's tab, found the way a screen reader names it. */
const star = (title: string) =>
  within(screen.getByRole("tab", { name: new RegExp(`^${title}$`) })).getByRole("button", {
    name: `Favourite ${title}`,
  });

describe("App: the tab favourite (P3.6 S1.3)", () => {
  it("puts the toggle inside every document tab, and only there", async () => {
    backend = shellWithTwoDocuments();

    render(<Root />);
    await openBothDocuments();

    // Each document tab carries one.
    expect(star("LEA")).toBeInTheDocument();
    expect(star("Maastricht")).toBeInTheDocument();

    // Home does not: it is not a document.
    const home = screen.getByRole("tab", { name: "Home" });
    expect(within(home).queryByRole("button")).toBeNull();

    // Neither does the catalogue tab: it is a navigation surface, not a document. It has its own
    // close control, so the assertion is scoped to a favourite control rather than to buttons.
    const allTools = screen.getByRole("tab", { name: /all tools/i });
    expect(within(allTools).queryByRole("button", { name: /^Favourite / })).toBeNull();
  });

  it("toggles the state without switching or closing the tab", async () => {
    backend = shellWithTwoDocuments();

    render(<Root />);
    await openBothDocuments();
    // Maastricht was opened last, so it is the document on screen.
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();

    const lea = star("LEA");
    expect(lea).toHaveAttribute("aria-pressed", "false");

    fireEvent.click(lea);

    await waitFor(() => expect(star("LEA")).toHaveAttribute("aria-pressed", "true"));
    // Selecting the document is *not* what the star does: the page being read is unchanged...
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "LEA" })).toHaveAttribute("aria-selected", "false");
    // ...and the tab is still open.
    expect(screen.getAllByRole("tab")).toHaveLength(4);
  });

  it("keeps favourites independent per document", async () => {
    backend = shellWithTwoDocuments();

    render(<Root />);
    await openBothDocuments();

    fireEvent.click(star("LEA"));
    await waitFor(() => expect(star("LEA")).toHaveAttribute("aria-pressed", "true"));

    // A favourite is a property of one document, not a mode of the strip: the other tab is
    // untouched, and a second toggle does not disturb the first.
    expect(star("Maastricht")).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(star("Maastricht"));
    await waitFor(() => expect(star("Maastricht")).toHaveAttribute("aria-pressed", "true"));
    expect(star("LEA")).toHaveAttribute("aria-pressed", "true");
  });

  it("reads the saved favourites back on mount", async () => {
    // Seeded the way a previous session would have left it: the strip must open with LEA starred
    // and Maastricht not, without the user clicking anything.
    backend = shellWithTwoDocuments(JSON.stringify(["lea"]));

    render(<Root />);
    await openBothDocuments();

    await waitFor(() => expect(star("LEA")).toHaveAttribute("aria-pressed", "true"));
    expect(star("Maastricht")).toHaveAttribute("aria-pressed", "false");
  });

  it("writes the favourite set through AppState", async () => {
    backend = shellWithTwoDocuments();

    render(<Root />);
    await openBothDocuments();

    fireEvent.click(star("LEA"));
    await waitFor(() =>
      expect(backend!.callsTo("set_app_state").some((call) => call.key === FAVOURITES_KEY)).toBe(
        true,
      ),
    );

    // The last write for this key must name the starred document. Asserting the contents rather
    // than only the call is what distinguishes "persisted" from "posted an empty row".
    const writes = backend!.callsTo("set_app_state").filter((call) => call.key === FAVOURITES_KEY);
    const last = JSON.parse(String(writes[writes.length - 1].value)) as string[];
    expect(last).toContain("lea");
    expect(last).not.toContain("maastricht");
  });
});
