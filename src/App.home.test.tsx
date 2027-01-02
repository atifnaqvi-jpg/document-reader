/**
 * P3.6 S1.4: the minimal Home surface (design Q1).
 *
 * ## What the ruling asks for, and why the test mounts the app
 *
 * Q1 rules a minimal Home surface: **recent documents** and a **tool entry point**, with no
 * promotion, no cloud and no sign-in affordances, and an honest empty state (*"No documents
 * yet. Open a PDF to begin."*). Every clause is a statement about what a user sees and can
 * click in the running shell, so each test mounts `Root` and asks the accessibility tree --
 * the P3.4 defect class, where a surface existed and was imported by nothing.
 *
 * ## The mutations these are written against
 *
 * 1. Show the empty state over a non-empty library → `lists the most recent documents` dies.
 * 2. Order recent documents oldest-first, or ignore `lastOpenedAt` → the order assertion dies.
 * 3. Make the tool entry point a no-op → `opens the tool panel` dies.
 * 4. Add a "Sign in" (or "Upgrade", "Cloud") affordance → `offers no promotion…` dies.
 * 5. Make the Home surface unreachable (render a different default) → every case here dies at
 *    `region "Home"`, which is why the surface is queried by role rather than by text.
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

const pdf = (
  id: string,
  title: string,
  times: { lastOpenedAt?: number | null; addedAt?: number } = {},
): LibraryEntry => ({
  id,
  title,
  author: null,
  pages: 3,
  format: "pdf",
  path: `/books/${id}.pdf`,
  missing: false,
  addedAt: times.addedAt ?? 1,
  lastOpenedAt: times.lastOpenedAt === undefined ? 2 : times.lastOpenedAt,
  encrypted: false,
});

function shellWith(entries: LibraryEntry[]): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => entries);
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

/** The Home surface, found by the region name -- not by its heading, which a stub also has. */
const home = () => screen.getByRole("region", { name: "Home" });

describe("App: the Home surface (P3.6 S1.4)", () => {
  it("shows the honest empty state on a first run, and still offers a tool entry point", async () => {
    backend = shellWith([]);

    render(<Root />);

    // The exact sentence the ruling names, inside the Home surface and not merely somewhere.
    expect(
      await within(home()).findByText("No documents yet. Open a PDF to begin."),
    ).toBeInTheDocument();
    // The tool entry point exists even with nothing to read: it is not conditional on a document.
    expect(within(home()).getByRole("button", { name: "All tools" })).toBeInTheDocument();
  });

  it("lists the most recent documents, newest first, when the library is not empty", async () => {
    // Order is the claim: B was opened last, C was only added, A was opened long ago. `addedAt`
    // is the fallback for a document never opened, which is what the backend's own ordering does.
    backend = shellWith([
      pdf("c", "C", { lastOpenedAt: null, addedAt: 7 }),
      pdf("a", "A", { lastOpenedAt: 5 }),
      pdf("b", "B", { lastOpenedAt: 9 }),
    ]);

    render(<Root />);

    const recent = await within(home()).findByRole("list", { name: "Recent documents" });
    const titles = within(recent)
      .getAllByRole("button")
      .map((button) => button.textContent?.trim());
    expect(titles).toEqual(["B", "C", "A"]);

    // The empty state must not sit on top of a full library: a Home that says "No documents yet"
    // while three are listed is worse than a bare list.
    expect(
      within(home()).queryByText("No documents yet. Open a PDF to begin."),
    ).toBeNull();
  });

  it("opens a recent document when its row is clicked", async () => {
    backend = shellWith([pdf("lea", "LEA", { lastOpenedAt: 4 })]);

    render(<Root />);

    const row = await within(home()).findByRole("button", { name: /LEA/ });
    fireEvent.click(row);

    // The document opens for real: its viewer heading appears and its tab is selected. A row
    // that only highlighted would pass a "row clicked" assertion and still do nothing.
    await waitFor(() =>
      expect(screen.getByRole("heading", { name: "LEA" })).toBeInTheDocument(),
    );
    expect(screen.getByRole("tab", { name: "LEA" })).toHaveAttribute("aria-selected", "true");
  });

  it("opens the tool panel from the tool entry point", async () => {
    backend = shellWith([]);

    render(<Root />);

    fireEvent.click(within(home()).getByRole("button", { name: "All tools" }));

    // The entry point leads to the tool container, not to a dead button.
    expect(
      screen.getByRole("complementary", { name: "All tools panel" }),
    ).toBeInTheDocument();
  });

  it("offers Open PDF at the top of Home and in the empty state, both opening the file picker", async () => {
    backend = shellWith([]);
    backend.on("plugin:dialog|open", () => null);

    render(<Root />);
    await within(home()).findByText("No documents yet. Open a PDF to begin.");

    const buttons = within(home()).getAllByRole("button", { name: "Open PDF…" });
    expect(buttons).toHaveLength(2);
    // The top one lives in the action row, not in the empty state.
    expect(buttons[0].closest(".home-actions")).not.toBeNull();
    expect(buttons[1].closest(".home-empty-block")).not.toBeNull();

    fireEvent.click(buttons[0]);
    await waitFor(() => expect(backend?.callsTo("plugin:dialog|open")).toHaveLength(1));
    fireEvent.click(buttons[1]);
    await waitFor(() => expect(backend?.callsTo("plugin:dialog|open")).toHaveLength(2));
  });

  it("keeps Open PDF at the top of Home when recent documents are listed", async () => {
    backend = shellWith([pdf("lea", "LEA", { lastOpenedAt: 4 })]);

    render(<Root />);
    await within(home()).findByRole("list", { name: "Recent documents" });

    const buttons = within(home()).getAllByRole("button", { name: "Open PDF…" });
    expect(buttons).toHaveLength(1);
    expect(buttons[0].closest(".home-actions")).not.toBeNull();
  });

  it("puts a decorative document icon beside each recent title", async () => {
    backend = shellWith([pdf("lea", "LEA", { lastOpenedAt: 4 })]);

    render(<Root />);
    const recent = await within(home()).findByRole("list", { name: "Recent documents" });
    const row = within(recent).getByRole("button", { name: /LEA/ });
    const icon = row.querySelector("svg");

    expect(icon).not.toBeNull();
    expect(icon).toHaveAttribute("aria-hidden", "true");
    expect(icon).toHaveAttribute("width", "16");
    expect(icon).toHaveAttribute("height", "16");
    expect(row).toHaveTextContent("LEA");
  });

  it("offers no promotion, cloud, or sign-in affordance", async () => {
    backend = shellWith([]);

    render(<Root />);
    await within(home()).findByText("No documents yet. Open a PDF to begin.");

    // Q1's scope, asserted rather than intended. Only interactive elements are scanned, so a
    // product name that happens to contain "Pro" is not mistaken for an upsell.
    const affordances = [
      ...within(home()).queryAllByRole("button"),
      ...within(home()).queryAllByRole("link"),
    ].map((element) => element.getAttribute("aria-label") ?? element.textContent ?? "");
    expect(affordances.join("\n")).not.toMatch(
      /sign in|log in|sign up|account|upgrade|subscribe|cloud|pricing|trial/i,
    );
  });
});
