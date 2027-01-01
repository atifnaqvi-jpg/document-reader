/**
 * P3.17 — the DocuPro brand surfaces.
 *
 * P3.17.1 is the icon set (an OS surface, guarded in `src-tauri/tests/brand_assets.rs`); this
 * mounted case pins the product name in the shell the icons accompany, so a brand change cannot
 * quietly drop the name a user sees in the toolbar.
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

function shellWithDocument(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf("maastricht", "Maastricht")]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => []);
  fake.on("redact_marks", () => []);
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

describe("P3.17.3: the in-app brand", () => {
  it("the toolbar shows the brand mark with its accessible label", async () => {
    backend = shellWithDocument();
    render(<Root />);
    const toolbar = await screen.findByRole("banner");
    const mark = within(toolbar).getByRole("img", { name: "DocuPro" });
    expect(mark.tagName.toLowerCase()).toBe("svg");
    expect(mark).toBeVisible();
    expect(mark.outerHTML).not.toContain("currentColor");
    expect(mark.outerHTML).toContain("#FCA80A");
    expect(within(toolbar).queryByText("DocuPro")).toBeNull();
  });

  it("settings shows the lockup, version and tagline", async () => {
    const fake = shellWithDocument();
    fake.on("default_pdf_status", () => ({
      supported: true,
      registered: false,
      isDefault: false,
    }));
    fake.on("plugin:app|version", () => "1.15.0");
    backend = fake;
    render(<Root />);
    await screen.findByRole("banner");

    fireEvent.click(screen.getByRole("button", { name: "☰ Menu" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Settings…" }));
    const dialog = await screen.findByRole("dialog", { name: "Settings" });
    const about = within(dialog).getByRole("region", { name: "About" });
    expect(within(about).getByRole("img", { name: "DocuPro lockup" })).toBeVisible();
    // The tagline is part of the lockup art; it must not be repeated as a second text element.
    expect(within(about).queryByText("Edit · Annotate · Manage Documents")).toBeNull();
    await waitFor(() => expect(within(about).getByText("Version 1.15.0")).toBeVisible());
  });
});
