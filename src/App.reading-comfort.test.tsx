/**
 * P3.11: reading comfort.
 *
 * Mounted-App tests for the viewer's reading-comfort controls (design
 * `docs/P3.11-reading-comfort-DESIGN.md`). Each test reaches the feature the way a user does:
 * open the View menu and choose it, then read the page column beside the document.
 */

import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { installFakeBackend, type FakeBackend } from "./test/tauri";
import type { LibraryEntry } from "./api/types";
import { quantisedScale } from "./components/ViewerStrip";

let backend: FakeBackend | null = null;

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
function shellWithDocument(): FakeBackend {
  const state: Record<string, string | null> = {};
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
  fake.on("get_document_page_render", (args) => {
    const page = args.page as number;
    const scale = quantisedScale(args.scale as number);
    return {
      page,
      width: Math.round(612 * scale),
      height: Math.round(792 * scale),
      bytes: "",
    };
  });
  fake.on("get_page_text_runs", () => []);
  fake.on("get_index_status", () => null);
  fake.on("compress_availability", () => null);
  return fake;
}

const library = () => screen.getByRole("complementary", { name: "Library" });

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

function canvas(): HTMLElement {
  const element = document.querySelector(".viewer-canvas");
  expect(element, "the page canvas must be mounted").not.toBeNull();
  return element as HTMLElement;
}

/** A manually driven requestAnimationFrame clock, because jsdom has no frame loop. */
function installFrameClock() {
  const originalRaf = window.requestAnimationFrame;
  const originalCancel = window.cancelAnimationFrame;
  const pending = new Map<number, FrameRequestCallback>();
  let nextId = 1;
  window.requestAnimationFrame = (callback) => {
    const id = nextId++;
    pending.set(id, callback);
    return id;
  };
  window.cancelAnimationFrame = (id) => {
    pending.delete(id);
  };
  return {
    frame(now: number) {
      const callbacks = Array.from(pending.values());
      pending.clear();
      act(() => {
        for (const callback of callbacks) callback(now);
      });
    },
    restore() {
      window.requestAnimationFrame = originalRaf;
      window.cancelAnimationFrame = originalCancel;
    },
  };
}

afterEach(() => {
  backend?.teardown();
  backend = null;
});

describe("P3.11.1: autoscroll", () => {
  it("autoscroll advances the page column without input and a key press pauses it", async () => {
    const clock = installFrameClock();
    const fake = shellWithDocument();
    backend = fake;
    render(<Root />);
    await openDocument();

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Autoscroll" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-autoscroll", "on"));

    // The choice reads back as pressed, like every other View-menu toggle.
    openMenu();
    expect(screen.getByRole("menuitem", { name: "Autoscroll" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    fireEvent.click(screen.getByRole("menuitem", { name: "Autoscroll" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-autoscroll", "off"));
    // Turn it back on for the scroll assertions.
    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Autoscroll" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-autoscroll", "on"));

    const page = canvas();
    page.scrollTop = 0;
    clock.frame(0);
    clock.frame(1000);
    expect(page.scrollTop).toBeGreaterThan(0);

    // A key press pauses the scroll; releasing the key resumes it.
    fireEvent.keyDown(window, { key: "a" });
    const pausedAt = page.scrollTop;
    clock.frame(2000);
    expect(page.scrollTop).toBe(pausedAt);
    fireEvent.keyUp(window, { key: "a" });
    clock.frame(3000);
    expect(page.scrollTop).toBeGreaterThan(pausedAt);

    // A pointer press pauses it too, and releasing resumes.
    fireEvent.pointerDown(window);
    const heldAt = page.scrollTop;
    clock.frame(4000);
    expect(page.scrollTop).toBe(heldAt);
    fireEvent.pointerUp(window);
    clock.frame(5000);
    expect(page.scrollTop).toBeGreaterThan(heldAt);

    // Turning autoscroll off stops the column.
    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Autoscroll" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-autoscroll", "off"));
    const stoppedAt = page.scrollTop;
    clock.frame(6000);
    clock.frame(7000);
    expect(page.scrollTop).toBe(stoppedAt);
    clock.restore();
  });

  it("autoscroll advances in every page layout", async () => {
    const clock = installFrameClock();
    const fake = shellWithDocument();
    backend = fake;
    render(<Root />);
    await openDocument();

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Autoscroll" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-autoscroll", "on"));

    const page = canvas();
    let now = 0;
    let previous = 0;
    // Single, continuous, facing, continuous facing.
    const layouts: [string | null, string][] = [
      [null, "single"],
      ["Continuous", "continuous"],
      ["Facing", "facing"],
      ["Continuous facing", "continuous-facing"],
    ];
    for (const [label, layout] of layouts) {
      if (label !== null) {
        openMenu();
        fireEvent.click(screen.getByRole("menuitem", { name: label }));
        await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-layout", layout));
      }
      page.scrollTop = previous;
      clock.frame(now);
      clock.frame(now + 1000);
      expect(
        page.scrollTop,
        `autoscroll must advance in ${layout} layout`,
      ).toBeGreaterThan(previous);
      previous = page.scrollTop;
      now += 2000;
    }
    clock.restore();
  });
});
