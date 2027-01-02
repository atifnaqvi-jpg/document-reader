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

import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { installFakeBackend, makeAnnotation, type FakeBackend } from "./test/tauri";
import type { Annotation, LibraryEntry } from "./api/types";
import { quantisedScale } from "./components/ViewerStrip";

let backend: FakeBackend | null = null;

// jsdom has no ResizeObserver and no layout. The viewer measures its page column through
// ResizeObserver (P3.10.3), so the mounted fit tests supply the observer and the width and
// height it reports, then deliver a fresh report when a pane opens or closes.
let columnRect = { width: 0, height: 0 };
let resizeObservers: MockResizeObserver[] = [];
const originalResizeObserver = (globalThis as { ResizeObserver?: unknown }).ResizeObserver;

class MockResizeObserver {
  private targets = new Set<Element>();
  private active = true;

  constructor(private callback: ResizeObserverCallback) {
    resizeObservers.push(this);
  }

  observe(target: Element) {
    this.targets.add(target);
    this.callback(
      [{ target, contentRect: { ...columnRect } } as unknown as ResizeObserverEntry],
      this as unknown as ResizeObserver,
    );
  }

  unobserve(target: Element) {
    this.targets.delete(target);
  }

  disconnect() {
    this.targets.clear();
    this.active = false;
  }

  deliver() {
    if (!this.active) return;
    for (const target of this.targets) {
      this.callback(
        [{ target, contentRect: { ...columnRect } } as unknown as ResizeObserverEntry],
        this as unknown as ResizeObserver,
      );
    }
  }
}

function installFakeColumn(width: number, height: number) {
  columnRect = { width, height };
  resizeObservers = [];
  (globalThis as { ResizeObserver?: unknown }).ResizeObserver = MockResizeObserver;
  return {
    set(nextWidth: number, nextHeight: number) {
      columnRect = { width: nextWidth, height: nextHeight };
    },
    notify() {
      for (const observer of resizeObservers) observer.deliver();
    },
  };
}

afterEach(() => {
  backend?.teardown();
  backend = null;
  (globalThis as { ResizeObserver?: unknown }).ResizeObserver = originalResizeObserver;
  resizeObservers = [];
  columnRect = { width: 0, height: 0 };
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
function shellWithDocument(
  stored: Record<string, string | null> = {},
  options: {
    pages?: number;
    annotations?: Annotation[];
    /** Nominal (scale-1) page size per page; the fake scales it like the backend does. */
    pageDims?: (page: number) => { width: number; height: number };
  } = {},
): {
  fake: FakeBackend;
  state: Record<string, string | null>;
} {
  const state = stored;
  const pageCount = options.pages ?? 3;
  const fake = installFakeBackend();
  fake.on("list_library", () => [{ ...pdf, pages: pageCount }]);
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
  fake.on("list_annotations", () => options.annotations ?? []);
  fake.on("list_form_fields", () => []);
  fake.on("redact_marks", () => []);
  fake.on("get_document_page_count", () => pageCount);
  fake.on("get_document_page_render", (args) => {
    const page = args.page as number;
    // The backend quantises the scale to 1/4 steps and renders at that step (render.rs
    // `quantised_scale`), so the fake must do the same or the viewer would be tested against
    // a renderer that no user runs — the 1.8.0 hand test found the page at the wrong size.
    const scale = quantisedScale(args.scale as number);
    const dims = options.pageDims?.(page) ?? { width: 612, height: 792 };
    return {
      page,
      width: Math.round(dims.width * scale),
      height: Math.round(dims.height * scale),
      bytes: "",
    };
  });
  fake.on("get_page_text_runs", () => []);
  fake.on("get_index_status", () => null);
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

describe("P3.10.2: the virtualised strip", () => {
  async function switchToContinuous() {
    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Continuous" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-layout", "continuous"));
  }

  function renderedPages(fake: FakeBackend, from = 0): Set<number> {
    return new Set(
      fake
        .callsTo("get_document_page_render")
        .slice(from)
        .map((call) => call.page as number),
    );
  }

  it("mounts only the nearby pages in continuous layout and a jump lands on its target", async () => {
    const { fake } = shellWithDocument({}, { pages: 10 });
    backend = fake;
    render(<Root />);
    await openDocument();

    const beforeLayout = fake.callsTo("get_document_page_render").length;
    await switchToContinuous();

    // Current page is 1: the window is page 1 and its neighbour, page 2 (viewport ± 1).
    await waitFor(() => expect(screen.getByAltText("Page 1")).toBeInTheDocument());
    await waitFor(() => expect(screen.getByAltText("Page 2")).toBeInTheDocument());
    await waitFor(() => expect(document.querySelectorAll(".page-stage")).toHaveLength(2));
    expect(screen.queryByAltText("Page 3")).toBeNull();

    // One render request for each mounted page, and none for the rest of the 10 pages.
    expect(renderedPages(fake, beforeLayout)).toEqual(new Set([0, 1]));

    // A jump from the Go menu moves the strip to its target page (page 10), and the far
    // pages are released rather than left mounted.
    const beforeJump = fake.callsTo("get_document_page_render").length;
    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: /last page/i }));

    await waitFor(() => expect(screen.getByText("10 / 10")).toBeInTheDocument());
    await waitFor(() => expect(screen.getByAltText("Page 10")).toBeInTheDocument());
    expect(screen.getByAltText("Page 9")).toBeInTheDocument();
    await waitFor(() => expect(document.querySelectorAll(".page-stage")).toHaveLength(2));
    expect(screen.queryByAltText("Page 1")).toBeNull();
    expect(screen.queryByAltText("Page 2")).toBeNull();
    expect(renderedPages(fake, beforeJump)).toEqual(new Set([8, 9]));
  });

  it("attaches overlays to the page they belong to", async () => {
    const annotation = makeAnnotation({ documentId: "maastricht", page: 1 });
    const { fake } = shellWithDocument({}, { pages: 10, annotations: [annotation] });
    backend = fake;
    render(<Root />);
    await openDocument();
    await switchToContinuous();

    await waitFor(() => expect(screen.getByAltText("Page 2")).toBeInTheDocument());
    const pageOne = screen.getByAltText("Page 1").closest(".page-stage") as HTMLElement;
    const pageTwo = screen.getByAltText("Page 2").closest(".page-stage") as HTMLElement;

    // The annotation is on page 2 (zero-based page 1), so it is drawn on that page's stage
    // and not on the first page's.
    await waitFor(() => expect(within(pageTwo).getByRole("button", { name: "note annotation" })).toBeInTheDocument());
    expect(within(pageOne).queryByRole("button", { name: "note annotation" })).toBeNull();
  });
});

describe("P3.10.3: zoom-to-fit", () => {
  function scales(fake: FakeBackend, page?: number): number[] {
    return fake
      .callsTo("get_document_page_render")
      .filter((call) => page === undefined || call.page === page)
      .map((call) => call.scale as number);
  }

  function hasScale(observed: number[], target: number): boolean {
    return observed.some((scale) => Math.abs(scale - target) < 1e-4);
  }

  it("fits the page column with Fit width and re-fits live when a pane closes", async () => {
    const column = installFakeColumn(600, 900);
    const { fake } = shellWithDocument();
    backend = fake;
    render(<Root />);
    await openDocument();
    // P3.18.1 D4: Comments is closed on a document with no annotations; open it so there is a
    // pane whose close widens the column, which is the behaviour this case measures.
    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: /comments pane/i }));

    openMenu();
    expect(screen.getByText("Zoom to fit")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("menuitem", { name: "Fit width" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-fit", "width"));

    // The page is 612pt wide at scale 1, so a 600px column fits it at 600/612 = 0.98, which
    // quantises to the 1.0 step (render.rs quantised_scale). The test asserts the scale the
    // viewer asks for AND the raster the backend really returns — 612px, a quarter-step
    // over the column, the accepted difference the design records (D4).
    await waitFor(() => expect(hasScale(scales(fake, 0), 600 / 612)).toBe(true));
    const image = await screen.findByAltText("Page 1");
    await waitFor(() => expect(image).toHaveAttribute("width", "612"));

    // Closing the Comments pane widens the page column; the page re-fits without a new choice.
    fireEvent.click(screen.getByRole("button", { name: "Close Comments" }));
    column.set(900, 900);
    act(() => column.notify());

    await waitFor(() => expect(hasScale(scales(fake, 0), 900 / 612)).toBe(true));
    await waitFor(() => expect(image).toHaveAttribute("width", "918")); // 612 * 1.5
  });

  it("fits the tallest page to the viewport height with one scale for the strip", async () => {
    installFakeColumn(816, 600);
    const { fake } = shellWithDocument(
      {},
      {
        pages: 3,
        pageDims: (page) =>
          page === 1
            ? { width: 612, height: 1200 }
            : { width: 612, height: 792 },
      },
    );
    backend = fake;
    render(<Root />);
    await openDocument();

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Continuous" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-layout", "continuous"));
    // Both mounted pages render at the manual zoom first, so their nominal sizes are known.
    await waitFor(() => expect(screen.getByAltText("Page 2")).toBeInTheDocument());

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Fit height" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-fit", "height"));

    // The tallest page is 1200pt; a 600px viewport fits it at 0.5, and the 792pt page in
    // the same strip is rendered at that same scale.
    await waitFor(() => expect(hasScale(scales(fake, 0), 0.5)).toBe(true));
    await waitFor(() => expect(hasScale(scales(fake, 1), 0.5)).toBe(true));
    await waitFor(() => expect(screen.getByAltText("Page 1")).toHaveAttribute("height", "396"));
    await waitFor(() => expect(screen.getByAltText("Page 2")).toHaveAttribute("height", "600"));
  });

  it("renders Actual size at scale 1.0", async () => {
    installFakeColumn(600, 900);
    const { fake } = shellWithDocument();
    backend = fake;
    render(<Root />);
    await openDocument();

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Actual size" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-fit", "actual"));

    await waitFor(() => {
      const observed = scales(fake, 0);
      expect(observed[observed.length - 1]).toBe(1);
    });
    const image = await screen.findByAltText("Page 1");
    await waitFor(() => expect(image).toHaveAttribute("width", "612"));
    expect(image).toHaveAttribute("height", "792");
  });

  it("reads a persisted fit choice back on the next launch", async () => {
    installFakeColumn(600, 900);
    const { fake, state } = shellWithDocument();
    backend = fake;
    const first = render(<Root />);
    await openDocument();

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Fit width" }));
    await waitFor(() => expect(state["reading.fit"]).toBe("width"));
    first.unmount();

    const before = fake.callsTo("get_document_page_render").length;
    render(<Root />);
    await openDocument();

    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-fit", "width"));
    // The relaunch re-fits without the user choosing it again.
    await waitFor(() =>
      expect(
        hasScale(
          fake
            .callsTo("get_document_page_render")
            .slice(before)
            .map((call) => call.scale as number),
          600 / 612,
        ),
      ).toBe(true),
    );
    openMenu();
    expect(screen.getByRole("menuitem", { name: "Fit width" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(screen.getByRole("menuitem", { name: "Fit page" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
  });
});

describe("P3.10.4: facing spreads", () => {
  async function switchToFacing() {
    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Facing" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-layout", "facing"));
  }

  function unitOf(pageLabel: string): HTMLElement {
    return screen.getByAltText(pageLabel).closest(".strip-unit") as HTMLElement;
  }

  it("lays a 5-page document out as cover alone right, then 2-up spreads, stepping by the spread", async () => {
    const { fake } = shellWithDocument({}, { pages: 5 });
    backend = fake;
    render(<Root />);
    await openDocument();
    await switchToFacing();

    // Cover alone on the right.
    await waitFor(() => expect(screen.getByAltText("Page 1")).toBeInTheDocument());
    expect(screen.queryByAltText("Page 2")).toBeNull();
    expect(unitOf("Page 1")).toHaveAttribute("data-align", "right");
    expect(screen.getByText("1 / 5")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Previous page" })).toBeDisabled();

    // Next moves by the spread to (2,3), not by a single page.
    fireEvent.click(screen.getByRole("button", { name: "Next page" }));
    await waitFor(() => expect(screen.getByAltText("Page 2")).toBeInTheDocument());
    await waitFor(() => expect(screen.getByAltText("Page 3")).toBeInTheDocument());
    expect(screen.queryByAltText("Page 1")).toBeNull();
    expect(screen.queryByAltText("Page 4")).toBeNull();
    expect(screen.getByText("2–3 / 5")).toBeInTheDocument();
    expect(unitOf("Page 2")).toBe(unitOf("Page 3"));

    // Then (4,5), with Next disabled on the final spread.
    fireEvent.click(screen.getByRole("button", { name: "Next page" }));
    await waitFor(() => expect(screen.getByAltText("Page 4")).toBeInTheDocument());
    await waitFor(() => expect(screen.getByAltText("Page 5")).toBeInTheDocument());
    expect(screen.getByText("4–5 / 5")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Next page" })).toBeDisabled();

    // Previous steps back by the spread, not to a single page inside (2,3).
    fireEvent.click(screen.getByRole("button", { name: "Previous page" }));
    await waitFor(() => expect(screen.getByText("2–3 / 5")).toBeInTheDocument());
    await waitFor(() => expect(screen.getByAltText("Page 2")).toBeInTheDocument());
  });

  it("jumps to page 3 by showing the spread (2,3) and the page-range indicator", async () => {
    const { fake } = shellWithDocument({}, { pages: 5 });
    backend = fake;
    fake.on("list_bookmarks", () => [
      {
        id: "b1",
        documentId: pdf.id,
        page: 2,
        offset: null,
        label: null,
        createdAt: 1,
      },
    ]);
    render(<Root />);
    await openDocument();
    await switchToFacing();

    openMenu();
    fireEvent.click(await screen.findByRole("menuitem", { name: "Page 3" }));
    await waitFor(() => expect(screen.getByText("2–3 / 5")).toBeInTheDocument());
    await waitFor(() => expect(screen.getByAltText("Page 2")).toBeInTheDocument());
    expect(screen.getByAltText("Page 3")).toBeInTheDocument();
    expect(screen.queryByAltText("Page 1")).toBeNull();
    expect(screen.queryByAltText("Page 4")).toBeNull();
  });

  it("puts an even document's odd tail alone on the left", async () => {
    const { fake } = shellWithDocument({}, { pages: 6 });
    backend = fake;
    render(<Root />);
    await openDocument();
    await switchToFacing();

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: /last page/i }));
    await waitFor(() => expect(screen.getByText("6 / 6")).toBeInTheDocument());
    await waitFor(() => expect(screen.getByAltText("Page 6")).toBeInTheDocument());
    expect(screen.queryByAltText("Page 5")).toBeNull();
    expect(unitOf("Page 6")).toHaveAttribute("data-align", "left");
  });

  it("fits the spread width from the rotated page dimensions", async () => {
    installFakeColumn(800, 900);
    const { fake } = shellWithDocument(
      {},
      {
        pages: 5,
        // Rotated pages: 792 wide by 612 tall (post-rotation RenderedPage dimensions).
        pageDims: () => ({ width: 792, height: 612 }),
      },
    );
    backend = fake;
    render(<Root />);
    await openDocument();
    await switchToFacing();

    fireEvent.click(screen.getByRole("button", { name: "Next page" }));
    await waitFor(() => expect(screen.getByAltText("Page 3")).toBeInTheDocument());

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Fit width" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-fit", "width"));

    // A 2-up spread is 792 + 792 = 1584pt wide, so an 800px column fits it at 800/1584.
    await waitFor(() =>
      expect(
        fake
          .callsTo("get_document_page_render")
          .filter((call) => call.page === 1 || call.page === 2)
          .some((call) => Math.abs((call.scale as number) - 800 / 1584) < 1e-4),
      ).toBe(true),
    );
  });
});


describe("P3.10.5: the thumbnails pane", () => {
  const THUMBNAIL_SCALE = 0.25;
  const thumbnails = () => screen.queryByRole("complementary", { name: "Thumbnails" });

  async function showThumbnails() {
    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: /show thumbnails pane/i }));
    await waitFor(() => expect(thumbnails()).not.toBeNull());
  }

  it("opens a sidebar pane beside the Library from the View menu, and closes it again", async () => {
    const { fake } = shellWithDocument();
    backend = fake;
    render(<Root />);
    await openDocument();

    // Closed by default.
    expect(thumbnails()).toBeNull();

    openMenu();
    const toggle = screen.getByRole("menuitem", { name: /show thumbnails pane/i });
    expect(toggle).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(toggle);

    await waitFor(() => expect(thumbnails()).not.toBeNull());
    const pane = thumbnails() as HTMLElement;
    // The pane is a sidebar beside the Library: a sibling of the Library in the workspace row.
    expect(pane.parentElement).toBe(library().parentElement);
    expect(library().nextElementSibling).toBe(pane);

    // The menu reads the pane open and can hide it again.
    openMenu();
    const hide = screen.getByRole("menuitem", { name: /hide thumbnails pane/i });
    expect(hide).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(hide);
    await waitFor(() => expect(thumbnails()).toBeNull());
  });

  it("renders thumbnails through the existing page-render command at the thumbnail scale", async () => {
    const { fake } = shellWithDocument({}, { pages: 3 });
    backend = fake;
    render(<Root />);
    await openDocument();

    const before = fake.callsTo("get_document_page_render").length;
    await showThumbnails();

    const pane = thumbnails() as HTMLElement;
    await waitFor(() => {
      expect(within(pane).getByAltText("Page 1 thumbnail")).toBeInTheDocument();
      expect(within(pane).getByAltText("Page 2 thumbnail")).toBeInTheDocument();
      expect(within(pane).getByAltText("Page 3 thumbnail")).toBeInTheDocument();
    });

    const thumbnailCalls = fake
      .callsTo("get_document_page_render")
      .slice(before)
      .filter((call) => Math.abs((call.scale as number) - THUMBNAIL_SCALE) < 1e-4);
    expect(new Set(thumbnailCalls.map((call) => call.page as number))).toEqual(
      new Set([0, 1, 2]),
    );
  });

  it("jumps to the page whose thumbnail is clicked", async () => {
    const { fake } = shellWithDocument({}, { pages: 3 });
    backend = fake;
    render(<Root />);
    await openDocument();
    await showThumbnails();

    const pane = thumbnails() as HTMLElement;
    fireEvent.click(within(pane).getByRole("button", { name: "Go to page 3" }));

    await waitFor(() => expect(screen.getByText("3 / 3")).toBeInTheDocument());
    await waitFor(() => expect(screen.getByAltText("Page 3")).toBeInTheDocument());
  });
});

describe("P3.10.3: the quantised render scale", () => {
  it("buckets a sub-1.0 fit scale into its own 1/4 step, never 1.0", () => {
    // The 1.8.0 hand-test defect: a fit at 58% collided with the 1.0x cache entry.
    expect(quantisedScale(0.58)).toBe(0.5);
    expect(quantisedScale(0.5)).toBe(0.5);
    expect(quantisedScale(0.75)).toBe(0.75);
    expect(quantisedScale(1.0)).toBe(1.0);
    // Absurd scales clamp to the first step (0.25), not to 1.0.
    expect(quantisedScale(0)).toBe(0.25);
    expect(quantisedScale(-5)).toBe(0.25);
    expect(quantisedScale(1000)).toBe(8);
  });
});

describe("P3.10.3: a sub-1.0 fit renders at its own quantised scale", () => {
  it("does not show a 0.58 fit page at the 1.0x raster", async () => {
    // The 1.8.0 hand-test defect: Fit page in a 600px column on a 595pt-wide page is a fit
    // scale of ~0.58; the old cache key floored at 1.0 and served the 1.0x raster, so the
    // page showed at 100% while the control said 58%. It must be the 0.5 bucket instead.
    // A 600x900 column on the 595x842 page is a fit of 1.008 -> the 1.0 step; narrow the
    // column to 345x489 so the fit is 0.58, the value the hand test hit.
    const column = installFakeColumn(345, 489);
    const { fake } = shellWithDocument({}, { pages: 1, pageDims: () => ({ width: 595, height: 842 }) });
    backend = fake;
    render(<Root />);
    await openDocument();
    // P3.18.1 D4: open the Comments pane first; closing it is the gesture under test.
    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: /comments pane/i }));

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Fit page" }));
    await waitFor(() => expect(viewerRoot()).toHaveAttribute("data-fit", "page"));

    const image = await screen.findByAltText("Page 1");
    // 595 * 0.5 = 297.5 -> 298: the 0.5 bucket, never the 1.0x raster (595) the old key served.
    await waitFor(() => expect(image).toHaveAttribute("width", "298"));

    fireEvent.click(screen.getByRole("button", { name: "Close Comments" }));
    column.set(900, 900);
    act(() => column.notify());
    await waitFor(() => expect(image).not.toHaveAttribute("width", "298"));
  });
});
