/**
 * P3.6 S2.2: pinned vs one-shot tools (design Q4).
 *
 * ## The rule this pins
 *
 * A **pinned** tool stays active for repeated use: two consecutive placements both use it.
 * An **unpinned** (one-shot) tool fires once and the page returns to Select.
 *
 * The acceptance is behavioural, so the test draws rather than reads state: the overlay is
 * mounted beside the rail, the drags go through the real gesture path, and the assertion is on
 * the kind that reached `add_annotation` and on the rail's own pressed state afterwards.
 *
 * ## The distinction that cannot be faked
 *
 * The revert must coincide with a **written row**, not with a pointer release. A stray tap
 * (a zero-size drag the overlay refuses) writes nothing, so it must not consume a one-shot
 * tool -- otherwise the tool disappears on a misclick. The third case drags with no distance
 * and requires the tool to survive, then draws for real and requires it to be consumed.
 *
 * ## What made it fail before
 *
 * There was no pin control and no revert at all: a tool stayed active until clicked again, so
 * `Keep tool active` did not exist and a second drag with a tool the user meant to use
 * once wrote a second row.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { EditorProvider } from "../state/EditorProvider";
import { AnnotationOverlay } from "./AnnotationOverlay";
import { ToolRail } from "./ToolRail";
import { installFakeBackend, type FakeBackend } from "../test/tauri";

let backend: FakeBackend | null = null;

afterEach(() => {
  backend?.teardown();
  backend = null;
});

/** The rail plus a live page overlay, inside one editor context. */
function renderShell(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_annotations", () => []);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("redact_marks", () => []);
  fake.on("add_annotation", (args) => ({
    id: `a${fake.callsTo("add_annotation").length}`,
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

/** jsdom has no `PointerEvent`; the same helper the rail and opacity tests use. */
function pointer(target: HTMLElement, type: string, x: number, y: number) {
  const event = new MouseEvent(type, { clientX: x, clientY: y, bubbles: true, cancelable: true });
  Object.defineProperty(event, "pointerId", { value: 1 });
  fireEvent(target, event);
}

function overlay(): HTMLElement {
  const node = document.querySelector(".annotation-overlay") as HTMLElement | null;
  expect(node, "the overlay must render").not.toBeNull();
  return node!;
}

/** A drag that writes one annotation. */
async function draw(fake: FakeBackend, x0: number, y0: number, x1: number, y1: number) {
  const before = fake.callsTo("add_annotation").length;
  pointer(overlay(), "pointerdown", x0, y0);
  pointer(overlay(), "pointermove", x1, y1);
  pointer(overlay(), "pointerup", x1, y1);
  await waitFor(() => expect(fake.callsTo("add_annotation").length).toBeGreaterThan(before));
}

const commentMode = () => screen.getByRole("group", { name: "Comment" });
const selectButton = () => screen.getByRole("button", { name: "Select" });
/** The rail's single pin toggle (Q4 does not make the flag per-kind). */
const pinToggle = () => screen.getByRole("button", { name: "Keep tool active" });

/** Chooses Underline from the comment mode's dropdown. */
function chooseUnderline() {
  fireEvent.click(within(commentMode()).getByRole("button", { name: "Comment variants" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Underline" }));
}

describe("P3.6 S2.2: a pinned tool stays, a one-shot tool reverts", () => {
  it("reverts to Select after one placement when unpinned", async () => {
    const fake = renderShell();
    chooseUnderline();

    // The pin control reads as pinned: a tool stays active by default, the behaviour the
    // palette already had.
    const pin = pinToggle();
    expect(pin).toHaveAttribute("aria-pressed", "true");
    // Unpin it: the next placement will be a single use.
    fireEvent.click(pin);
    expect(pinToggle()).toHaveAttribute("aria-pressed", "false");

    await draw(fake, 20, 20, 80, 40);

    // One placement, and the page returns to Select -- the mode is no longer in force.
    expect(fake.callsTo("add_annotation")).toHaveLength(1);
    expect(selectButton()).toHaveAttribute("aria-pressed", "true");
    expect(within(commentMode()).getByRole("button", { name: "Comment" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );

    // A second drag with no tool writes nothing: the one-shot tool was consumed.
    pointer(overlay(), "pointerdown", 120, 120);
    pointer(overlay(), "pointermove", 180, 160);
    pointer(overlay(), "pointerup", 180, 160);
    await waitFor(() => expect(fake.callsTo("add_annotation")).toHaveLength(1));
  });

  it("uses a pinned tool for two consecutive placements", async () => {
    const fake = renderShell();
    chooseUnderline();

    // Pinned by default, and this test keeps it that way.
    expect(pinToggle()).toHaveAttribute("aria-pressed", "true");

    await draw(fake, 20, 20, 80, 40);
    // Still in force after the first placement.
    expect(within(commentMode()).getByRole("button", { name: "Comment" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    await draw(fake, 120, 60, 180, 90);

    expect(fake.callsTo("add_annotation")).toHaveLength(2);
    const kinds = fake.callsTo("add_annotation").map(
      (call) => (call as unknown as { kind: string }).kind,
    );
    expect(kinds).toEqual(["underline", "underline"]);
  });

  it("does not consume a one-shot tool on a drag that writes nothing", async () => {
    const fake = renderShell();
    chooseUnderline();
    fireEvent.click(pinToggle());

    // A stray tap: zero distance, so the overlay refuses to write a zero-size mark.
    pointer(overlay(), "pointerdown", 40, 40);
    pointer(overlay(), "pointerup", 40, 40);
    expect(fake.callsTo("add_annotation")).toHaveLength(0);

    // The tool must still be in force -- a refused drag is not a use.
    expect(within(commentMode()).getByRole("button", { name: "Comment" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    // And a real drag now consumes it, writing exactly one row.
    await draw(fake, 20, 20, 80, 40);
    expect(fake.callsTo("add_annotation")).toHaveLength(1);
    expect(selectButton()).toHaveAttribute("aria-pressed", "true");
  });

  it("does not consume a one-shot tool when the write itself fails", async () => {
    const fake = renderShell();
    chooseUnderline();
    fireEvent.click(pinToggle());
    // The backend refuses the write. Nothing is placed, so the tool must survive -- the revert
    // is tied to a written row, not to the gesture. This is the case that tells "consume
    // because a drag happened" apart from "consume because a mark was made": the earlier
    // zero-size case returns before `create` is ever reached.
    fake.on("add_annotation", () => {
      throw new Error("disk full");
    });

    pointer(overlay(), "pointerdown", 20, 20);
    pointer(overlay(), "pointermove", 80, 40);
    pointer(overlay(), "pointerup", 80, 40);

    // The attempt reached the backend and was refused...
    await waitFor(() => expect(fake.callsTo("add_annotation")).toHaveLength(1));
    // ...and the unpinned tool is still in force, because no row was written.
    expect(within(commentMode()).getByRole("button", { name: "Comment" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });
});
