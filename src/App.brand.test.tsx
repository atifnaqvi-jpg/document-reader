/**
 * P3.17 — the DocuPro brand surfaces.
 *
 * P3.17.1 is the icon set (an OS surface, guarded in `src-tauri/tests/brand_assets.rs`); this
 * mounted case pins the product name in the shell the icons accompany, so a brand change cannot
 * quietly drop the name a user sees in the toolbar.
 */

import { render, screen, within } from "@testing-library/react";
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

describe("P3.17.1: the brand icon set", () => {
  it("the shell carries the DocuPro brand name in the toolbar", async () => {
    backend = shellWithDocument();
    render(<Root />);
    const toolbar = await screen.findByRole("banner");
    expect(within(toolbar).getByText("DocuPro")).toBeVisible();
  });
});
