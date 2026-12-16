/**
 * P3.2 SCOPE-A: the Protect dialog actually calls `protect_document`, with every bit explicit.
 *
 * The defect these tests exist for is not "the dialog looks wrong". It is that `protect_document` was
 * registered, tested and **unreachable** -- so the suite proved things about code the product could
 * not run. A test that only checked the dialog renders would leave that possible, so the first test
 * below asserts the invocation itself.
 *
 * The D-PR3 tests are the sharp ones. lopdf's `Permissions::default()` is `all()`, so a dialog that
 * inherited a default and rendered it would look *identical* to this one while shipping a document
 * granting every ability it appears to withhold. Nothing about the rendering distinguishes them;
 * only the payload does. So the payload is what is asserted.
 */

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import {
  DEFAULT_PERMISSIONS,
  PERMISSIONS,
  ProtectAction,
  ProtectDialog,
} from "./ProtectDialog";

vi.mock("../api/invoke", () => ({
  protectDocument: vi.fn(),
  toAppError: (error: unknown) => ({
    message: error instanceof Error ? error.message : String(error),
  }),
}));

const { protectDocument } = await import("../api/invoke");
const protectMock = vi.mocked(protectDocument);

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

/** Fill the three password fields so the dialog is submittable. */
function fillPasswords(user = "open-me", owner = "own-me") {
  fireEvent.change(screen.getByLabelText(/password to open/i), { target: { value: user } });
  fireEvent.change(screen.getByLabelText(/repeat the password/i), { target: { value: user } });
  fireEvent.change(screen.getByLabelText(/owner password/i), { target: { value: owner } });
}

const protectButton = () => screen.getByRole("button", { name: /^protect$/i });

describe("ProtectDialog", () => {
  it("calls protect_document, so the command finally has a caller", async () => {
    protectMock.mockResolvedValue({ path: "/tmp/report (protected).pdf", pages: 3 });
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);

    fillPasswords();
    fireEvent.click(protectButton());

    await waitFor(() => expect(protectMock).toHaveBeenCalledTimes(1));
    expect(protectMock).toHaveBeenCalledWith(
      "doc-1",
      "open-me",
      "own-me",
      DEFAULT_PERMISSIONS,
    );
  });

  it("sends all seven permissions explicitly, none omitted", async () => {
    protectMock.mockResolvedValue({ path: "/tmp/x.pdf", pages: 1 });
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);

    fillPasswords();
    fireEvent.click(protectButton());
    await waitFor(() => expect(protectMock).toHaveBeenCalled());

    const permissions = protectMock.mock.calls[0][3];
    // Every `/P` bit the backend knows about must be present. A missing field would deserialize to
    // `false` in Rust and silently deny an ability the user left ticked -- the mirror of the D-PR3
    // failure and just as invisible.
    expect(Object.keys(permissions).sort()).toEqual(
      [
        "annotate",
        "assemble",
        "copy",
        "fillForms",
        "modify",
        "print",
        "printHighQuality",
      ].sort(),
    );
    // And every one of them is actually ticked on screen, matching what is sent. A dialog whose
    // boxes disagree with its payload is the "looks restricted, grants everything" shape.
    expect(PERMISSIONS).toHaveLength(7);
    for (const permission of PERMISSIONS) {
      const box = screen.getByRole("checkbox", { name: permission.label });
      expect(box).toBeChecked();
      expect(permissions[permission.key]).toBe(true);
    }
  });

  it("unticking a box removes exactly that bit and nothing else", async () => {
    protectMock.mockResolvedValue({ path: "/tmp/x.pdf", pages: 1 });
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);

    fillPasswords();
    // Two ticks, not one. With a single untick, a toggle that rebuilt the struct from the
    // all-true default produces the *same* answer and the test silently proves nothing -- that
    // mutant survived until this line was added. Two untickings make the difference visible: any
    // toggle that writes more than the one key it was given re-grants the other box.
    fireEvent.click(screen.getByRole("checkbox", { name: "Copy text and images" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "Change the contents" }));
    fireEvent.click(protectButton());
    await waitFor(() => expect(protectMock).toHaveBeenCalled());

    const permissions = protectMock.mock.calls[0][3];
    expect(permissions.copy).toBe(false);
    expect(permissions.modify).toBe(false);
    // The other five are untouched. A toggle that wrote the whole struct would fail here, and the
    // resulting file would deny abilities the user never chose to remove.
    expect(permissions).toEqual({ ...DEFAULT_PERMISSIONS, copy: false, modify: false });
  });

  it("will not submit while the two opening passwords differ", async () => {
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);

    fireEvent.change(screen.getByLabelText(/password to open/i), { target: { value: "a" } });
    fireEvent.change(screen.getByLabelText(/repeat the password/i), { target: { value: "b" } });
    fireEvent.change(screen.getByLabelText(/owner password/i), { target: { value: "c" } });

    expect(protectButton()).toBeDisabled();
    expect(screen.getByText(/do not match/i)).toBeTruthy();
    fireEvent.click(protectButton());
    expect(protectMock).not.toHaveBeenCalled();
  });

  it("refuses an owner password equal to the opening password, and says why", async () => {
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);

    // Equal passwords make every permission above advisory: whoever can open the file can also lift
    // its restrictions. Accepting this silently would produce a document whose checkboxes are
    // decoration, which is worse than not offering them.
    fillPasswords("same", "same");

    expect(protectButton()).toBeDisabled();
    expect(screen.getByText(/must differ/i)).toBeTruthy();
    fireEvent.click(protectButton());
    expect(protectMock).not.toHaveBeenCalled();
  });

  it("requires an owner password rather than defaulting it", async () => {
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);

    fireEvent.change(screen.getByLabelText(/password to open/i), { target: { value: "a" } });
    fireEvent.change(screen.getByLabelText(/repeat the password/i), { target: { value: "a" } });

    expect(protectButton()).toBeDisabled();
    expect(screen.getByText(/Set an owner password/i)).toBeTruthy();
  });

  it("shows where the copy landed, and says the original was not touched", async () => {
    protectMock.mockResolvedValue({ path: "/papers/report (protected).pdf", pages: 3 });
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);

    fillPasswords();
    fireEvent.click(protectButton());

    await waitFor(() =>
      expect(screen.getByText("/papers/report (protected).pdf")).toBeTruthy(),
    );
    expect(screen.getByText(/reopened with the password/i)).toBeTruthy();
    // Stated before the click as well as after: D-PR4 writes a sibling, and a user who expects their
    // original to change will look for the change and find none.
    expect(screen.getByText(/never modified/i)).toBeTruthy();
  });

  it("reports the backend's own sentence when protection fails", async () => {
    // `protect_save` verifies by reopening the output; a failure there is a real refusal with a
    // specific reason. Rewording it in the UI would be a second place for those reasons to drift.
    protectMock.mockRejectedValue(new Error("the written file did not reopen with its password"));
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);

    fillPasswords();
    fireEvent.click(protectButton());

    await waitFor(() =>
      expect(screen.getByRole("alert").textContent).toMatch(/did not reopen/i),
    );
  });

  it("clears the passwords after a successful protect", async () => {
    protectMock.mockResolvedValue({ path: "/tmp/x.pdf", pages: 1 });
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);

    fillPasswords();
    fireEvent.click(protectButton());
    await waitFor(() => expect(screen.getByText("/tmp/x.pdf")).toBeTruthy());

    // Not retained: the copy has its password, and leaving them in state would let a second click
    // protect again with a password the user has stopped looking at.
    expect(screen.getByLabelText(/password to open/i)).toHaveValue("");
    expect(screen.getByLabelText(/owner password/i)).toHaveValue("");
  });

  it("states the output convention before the user commits", () => {
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);
    expect(screen.getByText(/writes a new file beside the original/i)).toBeTruthy();
  });

  it("the toolbar trigger opens the dialog", () => {
    render(<ProtectAction documentId="doc-1" />);
    expect(screen.queryByText(/Protect with password/i)).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: /protect…/i }));
    expect(screen.getByText(/Protect with password/i)).toBeTruthy();
  });
});

/**
 * P3.7d D-7: the dialog was pinned under its button and covered the page header.
 *
 * These are mounted tests, not stylesheet reads, because "can be moved" is behaviour: the
 * offset has to reach the element, survive a drag update, stop at the viewport edge, and be
 * gone when the dialog is next opened. A test that only saw `onPointerDown` in the source
 * would pass on a handle wired to a no-op.
 *
 * jsdom has no layout engine and no `PointerEvent`, so both gaps are filled explicitly: the
 * dialog's rect is stubbed (the clamp needs a box to clamp), and the events are real
 * `MouseEvent`s under the pointer type names, as in `FillSignSurface.test.tsx`.
 */
describe("D-7: the Protect dialog can be moved, and cannot be lost", () => {
  const dialog = () => screen.getByRole("group", { name: "Protect with password" });
  const handle = () => screen.getByTestId("protect-dialog-handle");

  /** The untransformed box a browser would report; jsdom reports zeros for everything. */
  function stubRect(left: number, top: number, width: number, height: number) {
    const element = dialog();
    element.getBoundingClientRect = () =>
      ({
        x: left,
        y: top,
        left,
        top,
        right: left + width,
        bottom: top + height,
        width,
        height,
        toJSON: () => ({}),
      }) as DOMRect;
  }

  function pointer(target: HTMLElement, type: string, x: number, y: number) {
    const event = new MouseEvent(type, {
      clientX: x,
      clientY: y,
      bubbles: true,
      cancelable: true,
    });
    Object.defineProperty(event, "pointerId", { value: 1 });
    fireEvent(target, event);
  }

  /** The applied translation, so a drag is asserted where the user would see it. */
  const transform = () => dialog().style.transform;

  it("moves by the drag distance when its handle is dragged", () => {
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);
    stubRect(100, 80, 320, 400);
    expect(transform()).toBe("");

    pointer(handle(), "pointerdown", 200, 100);
    pointer(handle(), "pointermove", 260, 130);
    pointer(handle(), "pointerup", 260, 130);

    expect(transform()).toBe("translate(60px, 30px)");
    // The dialog is still the toolbar-strip fieldset: the move is a translation, not a modal.
    expect(dialog().className).toContain("protect-dialog");
  });

  it("clamps at the viewport edge so it cannot be dragged out of reach", () => {
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);
    stubRect(100, 80, 320, 400);

    pointer(handle(), "pointerdown", 200, 100);
    // Far past the bottom-right corner: jsdom's viewport is 1024x768, so the box
    // (left 100, top 80, 320x400) can travel at most 604 right and 288 down.
    pointer(handle(), "pointermove", 5000, 5000);

    expect(transform()).toBe("translate(604px, 288px)");

    // And the opposite direction: it may reach the top-left edge but not pass it.
    pointer(handle(), "pointermove", -5000, -5000);
    expect(transform()).toBe("translate(-100px, -80px)");
    pointer(handle(), "pointerup", -5000, -5000);
  });

  it("is moved by the arrow keys too, so a pointer is not required", () => {
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);
    stubRect(100, 80, 320, 400);

    const grip = handle();
    grip.focus();
    fireEvent.keyDown(grip, { key: "ArrowRight" });
    fireEvent.keyDown(grip, { key: "ArrowRight" });
    expect(transform()).toBe("translate(20px, 0px)");

    fireEvent.keyDown(grip, { key: "ArrowDown" });
    expect(transform()).toBe("translate(20px, 10px)");
  });

  it("is back at its origin when it is closed and reopened", () => {
    render(<ProtectAction documentId="doc-1" />);
    fireEvent.click(screen.getByRole("button", { name: /protect…/i }));
    stubRect(100, 80, 320, 400);

    pointer(handle(), "pointerdown", 200, 100);
    pointer(handle(), "pointermove", 260, 130);
    pointer(handle(), "pointerup", 260, 130);
    expect(transform()).toBe("translate(60px, 30px)");

    fireEvent.click(screen.getByRole("button", { name: /^cancel$/i }));
    fireEvent.click(screen.getByRole("button", { name: /protect…/i }));

    // A remembered spot is a configuration the user did not ask for; the next open is where
    // the dialog always opens.
    expect(transform()).toBe("");
  });
});

/**
 * P3.7d D-8: the title escaped the dialog's top border, and the only grab point was the title.
 *
 * Both faults came from one element. The title was a `<legend>`, and a legend is not laid out
 * inside its fieldset like a normal child: the UA positions it against the fieldset's *border*
 * box and the fieldset does not clip it, so the caption straddles -- and then sits above -- the
 * top border. The same element was the whole drag handle, a ~20 px strip, so once the clamp let
 * it reach the viewport edge the dialog could not be grabbed again.
 *
 * ## Why the spill case is a model, stated as one
 *
 * jsdom has no layout engine (`getBoundingClientRect` returns zeros), so a browser's placement
 * of a legend cannot be measured here. The test applies the browser's rule to the *mounted* DOM
 * -- `titleTopIn` below -- and asserts the structural cause independently (`tagName`), so the
 * positional half cannot pass while the element is still a legend. A test that only read the
 * tag would be a rehearsal; a test that only read fabricated coordinates would be one too.
 *
 * ## What the four cases are for
 *
 * Case 2 and case 3 are the exclusions. They are load-bearing only because the handler moved to
 * the dialog: without `closest(...)` every press inside the dialog starts a drag, and a field
 * cannot be focused or a checkbox ticked. Their red-before evidence is therefore the body-drag
 * half of each test (the dialog was not draggable off the title before the fix), and the
 * mutation that removes `closest(...)` is what proves the exclusion itself.
 */
describe("D-8: the whole dialog drags, and its title stays inside it", () => {
  const dialog = () => screen.getByRole("group", { name: "Protect with password" });
  const title = () => screen.getByTestId("protect-dialog-handle");
  const hint = () => screen.getByText(/writes a new file beside the original/i);

  function stubRect(left: number, top: number, width: number, height: number) {
    const element = dialog();
    element.getBoundingClientRect = () =>
      ({
        x: left,
        y: top,
        left,
        top,
        right: left + width,
        bottom: top + height,
        width,
        height,
        toJSON: () => ({}),
      }) as DOMRect;
  }

  function pointer(target: HTMLElement, type: string, x: number, y: number) {
    const event = new MouseEvent(type, {
      clientX: x,
      clientY: y,
      bubbles: true,
      cancelable: true,
    });
    Object.defineProperty(event, "pointerId", { value: 1 });
    fireEvent(target, event);
  }

  const transform = () => dialog().style.transform;

  /**
   * The browser rule applied to the mounted DOM, because jsdom cannot lay anything out.
   *
   * A `<legend>` straddles its fieldset's top border (half its line box above the border); any
   * other child starts below the fieldset's top padding, which `App.css` sets to 12 px on
   * `.protect-dialog`. `LEGEND_STRADDLE` is half the legend's line box, a conservative 9 px.
   */
  function titleTopIn(dialogTop: number, element: HTMLElement): number {
    const LEGEND_STRADDLE = 9;
    const PADDING_TOP = 12;
    return element.tagName === "LEGEND" ? dialogTop - LEGEND_STRADDLE : dialogTop + PADDING_TOP;
  }

  it("starts a drag from the title", () => {
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);
    stubRect(100, 80, 320, 400);

    pointer(title(), "pointerdown", 200, 100);
    pointer(title(), "pointermove", 260, 130);
    pointer(title(), "pointerup", 260, 130);

    expect(transform()).toBe("translate(60px, 30px)");
  });

  it("leaves a text field usable: a press in it does not start a drag", () => {
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);
    stubRect(100, 80, 320, 400);

    const field = screen.getByLabelText(/password to open/i);
    pointer(field, "pointerdown", 200, 100);
    pointer(field, "pointermove", 260, 130);
    pointer(field, "pointerup", 260, 130);
    // A drag here would move the dialog out from under the caret instead of placing it.
    expect(transform()).toBe("");

    // And the rest of the dialog is still a drag target -- the half that is red before D-8.
    pointer(hint(), "pointerdown", 200, 100);
    pointer(hint(), "pointermove", 260, 130);
    pointer(hint(), "pointerup", 260, 130);
    expect(transform()).toBe("translate(60px, 30px)");
  });

  it("leaves a permission row clickable: a press on its label does not start a drag", () => {
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);
    stubRect(100, 80, 320, 400);

    const label = screen.getByRole("checkbox", { name: "Print" }).closest("label");
    expect(label).not.toBeNull();
    pointer(label as HTMLElement, "pointerdown", 200, 100);
    pointer(label as HTMLElement, "pointermove", 260, 130);
    pointer(label as HTMLElement, "pointerup", 260, 130);
    expect(transform()).toBe("");
    // The tick still happens, which is the reason the exclusion exists.
    fireEvent.click(screen.getByRole("checkbox", { name: "Print" }));
    expect(screen.getByRole("checkbox", { name: "Print" })).not.toBeChecked();
  });

  it("keeps the title inside the dialog's top edge instead of straddling it", () => {
    render(<ProtectDialog documentId="doc-1" onClose={() => {}} />);
    stubRect(100, 80, 320, 400);

    const heading = title();
    const dialogTop = dialog().getBoundingClientRect().top;

    expect(titleTopIn(dialogTop, heading)).toBeGreaterThanOrEqual(dialogTop);
    // The structural cause, asserted directly: the element the browser places inside the
    // padding must not be the one it places on the border.
    expect(heading.tagName).not.toBe("LEGEND");
    expect(heading.parentElement).toBe(dialog());
    expect(dialog().contains(heading)).toBe(true);
  });
});
