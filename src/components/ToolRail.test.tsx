/**
 * P3.6 S2.1: the tool rail.
 *
 * ## The rule this pins
 *
 * Design §4.1: each icon on the rail is a **mode**, and a mode with more than one behaviour
 * carries a **variant dropdown**. The acceptance is deliberately behavioural on three counts:
 *
 *   1. the dropdown exists and lists the mode's variants;
 *   2. the tick (`aria-checked`) follows the user's choice, so the rail says which variant a
 *      press of the icon will use;
 *   3. choosing a variant changes **what a drag on the page does** — not merely that some
 *      state moved. So the test mounts the real `AnnotationOverlay` and reads the kind that
 *      reached `add_annotation`.
 *
 * (3) is the one that cannot be satisfied by reading source text or by asserting a label: it
 * draws with the rail and asks the backend what was written. Asserting `aria-pressed` alone
 * would pass on a rail wired to nothing.
 *
 * ## What made it fail before
 *
 * There was no rail at all: the only way to choose a tool was the flat palette inside
 * `EditorPane`, so `ToolRail` did not exist, no group named `Comment` existed, and a drag
 * with nothing selected wrote nothing. The first three tests failed for want of the surface;
 * the completeness test failed for want of the exported data.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { EditorProvider } from "../state/EditorProvider";
import { AnnotationOverlay } from "./AnnotationOverlay";
import { RAIL_MODES, ToolRail } from "./ToolRail";
import { ANNOTATION_KINDS } from "../api/types";
import type { AnnotationKind } from "../api/types";
import { installFakeBackend, type FakeBackend } from "../test/tauri";

let backend: FakeBackend | null = null;

afterEach(() => {
  backend?.teardown();
  backend = null;
});

/** The rail plus a live page overlay, inside one editor context. */
function renderRail(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_annotations", () => []);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("redact_marks", () => []);
  fake.on("add_annotation", (args) => ({
    id: "a1",
    documentId: "doc-1",
    page: 0,
    kind: args.kind,
    data: String(args.data),
    text: null,
    createdAt: 1,
    modifiedAt: 1,
  }));

  render(
    <EditorProvider documentId="doc-1" page={0}>
      <ToolRail />
      <AnnotationOverlay
        metrics={{ pageNumber: 0, width: 612, height: 792, pageHeightPoints: 792, scale: 1 }}
        annotations={[]}
      />
    </EditorProvider>,
  );
  backend = fake;
  return fake;
}

/**
 * jsdom has no `PointerEvent`, so the coordinates are dropped unless the events are dispatched
 * as `MouseEvent`s under the pointer type names. Same helper as the opacity test, same reason.
 */
function pointer(target: HTMLElement, type: string, x: number, y: number) {
  const event = new MouseEvent(type, { clientX: x, clientY: y, bubbles: true, cancelable: true });
  Object.defineProperty(event, "pointerId", { value: 1 });
  fireEvent(target, event);
}

/** The rail node for one mode, found by the group the mode is wrapped in. */
const mode = (label: string) => screen.getByRole("group", { name: label });

/** Opens a mode's variant dropdown via its caret. */
function openVariants(label: string) {
  fireEvent.click(within(mode(label)).getByRole("button", { name: `${label} variants` }));
}

describe("P3.6 S2.1: the rail is a mode selector with variant dropdowns", () => {
  it("offers the comment icon's variants, and ticks the chosen one", () => {
    renderRail();

    openVariants("Comment");
    const menu = screen.getByRole("menu", { name: "Comment variants" });
    const items = within(menu).getAllByRole("menuitemradio");
    // The shipped markup variants, named for the user.
    expect(items.map((item) => item.textContent?.trim())).toEqual([
      "Highlight",
      "Underline",
      "Strike out",
      "Squiggly",
    ]);

    // Nothing is ticked before a choice: the rail must not claim a variant is in force when
    // no tool is active.
    expect(within(menu).getByRole("menuitemradio", { name: "Underline" })).toHaveAttribute(
      "aria-checked",
      "false",
    );

    fireEvent.click(within(menu).getByRole("menuitemradio", { name: "Underline" }));

    // The tick follows the choice, which is what "the current one" means.
    openVariants("Comment");
    const reopened = screen.getByRole("menu", { name: "Comment variants" });
    expect(within(reopened).getByRole("menuitemradio", { name: "Underline" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(within(reopened).getByRole("menuitemradio", { name: "Highlight" })).toHaveAttribute(
      "aria-checked",
      "false",
    );
    // And the mode icon reads as active, so the rail shows which mode owns the page.
    expect(within(mode("Comment")).getByRole("button", { name: "Comment" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });

  it("changes what a drag on the page does", async () => {
    const fake = renderRail();
    const overlay = document.querySelector(".annotation-overlay") as HTMLElement;
    expect(overlay).not.toBeNull();

    // With no tool chosen a drag writes nothing: the rail starts in Select, not in a tool.
    pointer(overlay, "pointerdown", 20, 20);
    pointer(overlay, "pointermove", 80, 40);
    pointer(overlay, "pointerup", 80, 40);
    expect(fake.callsTo("add_annotation")).toHaveLength(0);

    // Choose Underline from the rail, then drag again.
    openVariants("Comment");
    fireEvent.click(screen.getByRole("menuitemradio", { name: "Underline" }));
    pointer(overlay, "pointerdown", 20, 20);
    pointer(overlay, "pointermove", 80, 40);
    pointer(overlay, "pointerup", 80, 40);

    await waitFor(() => expect(fake.callsTo("add_annotation")).toHaveLength(1));
    // The kind that reached the backend is the one the rail chose -- the page mode actually
    // switched, not just an attribute.
    const call = fake.callsTo("add_annotation")[0] as unknown as { kind: string };
    expect(call.kind).toBe("underline");
  });

  it("keeps a single mode active: entering Redact takes the page from the comment tool", () => {
    renderRail();

    openVariants("Comment");
    fireEvent.click(screen.getByRole("menuitemradio", { name: "Highlight" }));
    expect(within(mode("Comment")).getByRole("button", { name: "Comment" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    fireEvent.click(screen.getByRole("button", { name: "Redact" }));

    // The redaction mode is now the one owning the page...
    expect(screen.getByRole("button", { name: "Redact" })).toHaveAttribute("aria-pressed", "true");
    // ...and the comment mode is not, because two full-surface modes at once would make what a
    // drag means depend on z-order.
    expect(within(mode("Comment")).getByRole("button", { name: "Comment" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
  });
});

describe("P3.6 S2.1: the rail offers every shipped annotation kind exactly once", () => {
  it("covers AnnotationKind with no omission and no duplicate", () => {
    const offered: AnnotationKind[] = RAIL_MODES.flatMap((entry) =>
      entry.variants.map((variant) => variant.kind),
    );
    // Exactly the shipped rail set: a kind added without a rail entry leaves a tool unreachable
    // from the mode surface, and a duplicate would put one kind under two modes. `image` is the
    // one deliberate exclusion (P3.12.1): images are placed from Fill & Sign, not drawn here.
    const railKinds = ANNOTATION_KINDS.filter((kind) => kind !== "image");
    expect([...offered].sort()).toEqual([...railKinds].sort());
    expect(offered).not.toContain("image");
    expect(new Set(offered).size).toBe(offered.length);
  });
});
