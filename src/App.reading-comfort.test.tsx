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
import type { LibraryEntry, PageTextRun } from "./api/types";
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
  await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
}

function openMenu() {
  fireEvent.click(screen.getByRole("button", { name: "Menu" }));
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

function makeRun(text: string, opIndex: number): PageTextRun {
  return {
    runId: { opIndex, operandPath: [0] },
    text,
    operator: "Tj",
    fontKey: "F1",
    fontName: "Helvetica",
    fontSize: 12,
    rect: { x0: 72, y0: 600, x1: 300, y1: 612 },
    width: 200,
    admissibility: { editable: true, gate: null, message: null },
    pairConfidence: "strong",
    fragmentCount: 1,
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

describe("P3.11.3: reading reflow", () => {
  it("renders the page's text runs as a single column and restores the page when left", async () => {
    const fake = shellWithDocument();
    backend = fake;
    fake.on("get_page_text_runs", (args) => {
      const page = args.page as number;
      if (page === 0) {
        return [
          makeRun("The first page opens the story.", 1),
          makeRun("Its second line continues.", 2),
        ];
      }
      if (page === 1) return [makeRun("The second page carries the plot.", 3)];
      return [];
    });
    render(<Root />);
    await openDocument();

    // The page image is the default view of record.
    await waitFor(() => expect(screen.getByAltText("Page 1")).toBeInTheDocument());

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Reflow" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-reflow", "on"));

    const column = screen.getByRole("article", { name: "Reflow text" });
    await waitFor(() =>
      expect(column).toHaveTextContent("The first page opens the story."),
    );
    expect(column).toHaveTextContent("Its second line continues.");
    // The reflow view is text, not the page image.
    expect(screen.queryByAltText("Page 1")).toBeNull();

    // The choice reads back as pressed, and the page is still navigable while reflowing.
    openMenu();
    expect(screen.getByRole("menuitem", { name: "Reflow" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("menu", { name: "Main menu" })).toBeNull());

    fireEvent.click(screen.getByLabelText("Next page"));
    await waitFor(() =>
      expect(screen.getByLabelText("Page number")).toHaveValue(2),
    );
    expect(screen.getByText("/ 3")).toBeInTheDocument();
    await waitFor(() =>
      expect(column).toHaveTextContent("The second page carries the plot."),
    );
    expect(column).not.toHaveTextContent("The first page opens the story.");

    // Leaving reflow restores the page view at the page the reader was on.
    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Reflow" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-reflow", "off"));
    await waitFor(() => expect(screen.getByAltText("Page 2")).toBeInTheDocument());
    expect(screen.queryByRole("article", { name: "Reflow text" })).toBeNull();
  });
});

describe("P3.11.4: read aloud", () => {
  it("reads the current page's text through the OS speech path and a page turn stops it", async () => {
    const fake = shellWithDocument();
    backend = fake;
    fake.on("get_document_page_text", (args) => {
      const page = args.page as number;
      return page === 0 ? "The first page read aloud." : "The second page read aloud.";
    });
    fake.on("speak_text", () => null);
    fake.on("stop_speaking", () => null);
    render(<Root />);
    await openDocument();

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Read aloud" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-read-aloud", "on"));
    await waitFor(() => expect(fake.callsTo("speak_text")).toHaveLength(1));
    expect(fake.callsTo("speak_text")[0]).toEqual({ text: "The first page read aloud." });

    // The choice reads back as pressed, like every other View-menu toggle.
    openMenu();
    expect(screen.getByRole("menuitem", { name: "Read aloud" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("menu", { name: "Main menu" })).toBeNull());

    // Turning the page stops the utterance and leaves read aloud off; it does not carry on
    // reading the next page on its own.
    fireEvent.click(screen.getByLabelText("Next page"));
    await waitFor(() => expect(fake.callsTo("stop_speaking")).toHaveLength(1));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-read-aloud", "off"));
    expect(fake.callsTo("speak_text")).toHaveLength(1);
  });

  it("stops when toggled off and reports an OS speech refusal", async () => {
    const fake = shellWithDocument();
    backend = fake;
    fake.on("get_document_page_text", () => "A page worth hearing.");
    fake.on("speak_text", () => null);
    fake.on("stop_speaking", () => null);
    render(<Root />);
    await openDocument();

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Read aloud" }));
    await waitFor(() => expect(fake.callsTo("speak_text")).toHaveLength(1));

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Read aloud" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-read-aloud", "off"));
    await waitFor(() => expect(fake.callsTo("stop_speaking")).toHaveLength(1));

    // No OS voices installed (or no engine on this platform) is surfaced, not swallowed.
    fake.on("speak_text", () => {
      throw { code: "OTHER", message: "no speech voices are installed" };
    });
    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Read aloud" }));
    await waitFor(() =>
      expect(screen.getByText(/no speech voices are installed/)).toBeInTheDocument(),
    );
    expect(viewerRoot()).toHaveAttribute("data-read-aloud", "off");
  });
});

describe("P3.11.2: the zoom floating menu", () => {
  it("opens over the page on Ctrl+scroll and applies a chosen zoom step", async () => {
    const fake = shellWithDocument();
    backend = fake;
    render(<Root />);
    await openDocument();

    const page = canvas();
    fireEvent.wheel(page, { ctrlKey: true, deltaY: -120, clientX: 180, clientY: 220 });

    const menu = await screen.findByRole("menu", { name: "Zoom" });
    // Anchored at the wheel gesture that opened it.
    expect(menu).toHaveStyle({ left: "180px", top: "220px" });
    // The menu overlays the page: it is mounted in the viewer, not in the scrolling page
    // column, and the page stays on screen underneath it.
    expect(
      viewerRoot().contains(menu),
      "the zoom menu must overlay the viewer rather than living in the scrolling column",
    ).toBe(true);
    expect(page.contains(menu), "the zoom menu must not sit in the page column's flow").toBe(
      false,
    );
    expect(screen.getByAltText("Page 1")).toBeInTheDocument();

    // The floating menu carries the viewer's zoom steps.
    for (const label of ["50%", "75%", "100%", "150%", "200%", "300%"]) {
      expect(within(menu).getByRole("menuitem", { name: label })).toBeInTheDocument();
    }

    // Picking a step applies it: the zoom control changes and the page re-renders at the
    // new scale. The menu closes once the choice is applied.
    expect(within(viewerRoot()).getByRole("combobox")).toHaveValue("2");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "150%" }));
    await waitFor(() =>
      expect(within(viewerRoot()).getByRole("combobox")).toHaveValue("1.5"),
    );
    await waitFor(() =>
      expect(screen.getByAltText("Page 1")).toHaveAttribute("width", "918"),
    );
    expect(screen.queryByRole("menu", { name: "Zoom" })).toBeNull();
  });

  it("does not hijack a plain scroll, and Escape dismisses the zoom menu", async () => {
    const fake = shellWithDocument();
    backend = fake;
    render(<Root />);
    await openDocument();

    const page = canvas();
    fireEvent.wheel(page, { deltaY: 120 });
    expect(screen.queryByRole("menu", { name: "Zoom" })).toBeNull();

    fireEvent.wheel(page, { ctrlKey: true, deltaY: -120 });
    await screen.findByRole("menu", { name: "Zoom" });
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("menu", { name: "Zoom" })).toBeNull());
  });
});

describe("P3.11.6: default-PDF manager", () => {
  it("asks before registering DocuPro as the default PDF handler and reports the registered state", async () => {
    const fake = shellWithDocument();
    backend = fake;
    let status = { supported: true, registered: false, isDefault: false };
    fake.on("default_pdf_status", () => status);
    fake.on("register_default_pdf", (args) => {
      expect(args).toEqual({ confirmed: true });
      status = { supported: true, registered: true, isDefault: false };
      return status;
    });
    fake.on("remove_default_pdf", (args) => {
      expect(args).toEqual({ confirmed: true });
      status = { supported: true, registered: false, isDefault: false };
      return status;
    });
    render(<Root />);

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Settings…" }));
    const dialog = await screen.findByRole("dialog", { name: "Settings" });
    const section = within(dialog).getByRole("region", { name: "Default PDF" });
    await waitFor(() =>
      expect(within(section).getByText(/not registered as a pdf handler/i)).toBeInTheDocument(),
    );

    // Nothing is written before the user confirms.
    const register = () =>
      within(section).getByRole("button", { name: /make docupro the default pdf handler/i });
    fireEvent.click(register());
    expect(fake.callsTo("register_default_pdf")).toHaveLength(0);
    fireEvent.click(within(section).getByRole("button", { name: "Cancel" }));
    expect(fake.callsTo("register_default_pdf")).toHaveLength(0);

    fireEvent.click(register());
    fireEvent.click(within(section).getByRole("button", { name: "Confirm" }));
    await waitFor(() =>
      expect(fake.callsTo("register_default_pdf")).toEqual([{ confirmed: true }]),
    );
    await waitFor(() =>
      expect(
        within(section).getByText(/registered as a pdf handler/i),
      ).toBeInTheDocument(),
    );

    // Removal is confirmed too, and the row reports the cleared state afterwards.
    fireEvent.click(within(section).getByRole("button", { name: /remove docupro from pdf handlers/i }));
    expect(fake.callsTo("remove_default_pdf")).toHaveLength(0);
    fireEvent.click(within(section).getByRole("button", { name: "Confirm" }));
    await waitFor(() =>
      expect(fake.callsTo("remove_default_pdf")).toEqual([{ confirmed: true }]),
    );
    await waitFor(() =>
      expect(within(section).getByText(/not registered as a pdf handler/i)).toBeInTheDocument(),
    );
  });

  it("states that default-PDF registration is Windows-only on an unsupported platform", async () => {
    const fake = shellWithDocument();
    backend = fake;
    fake.on("default_pdf_status", () => ({
      supported: false,
      registered: false,
      isDefault: false,
    }));
    render(<Root />);

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Settings…" }));
    const dialog = await screen.findByRole("dialog", { name: "Settings" });
    const section = within(dialog).getByRole("region", { name: "Default PDF" });
    await waitFor(() =>
      expect(within(section).getByText(/windows only/i)).toBeInTheDocument(),
    );
    expect(
      within(section).queryByRole("button", { name: /default pdf handler/i }),
    ).toBeNull();
    expect(fake.callsTo("register_default_pdf")).toHaveLength(0);
  });
});
