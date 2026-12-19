/**
 * P3.7d D-4: Protect and Sign are summoned, not always on screen.
 *
 * ## The defect this stops
 *
 * `App` rendered `<ProtectAction>` and `<SignAction>` unconditionally in the document row, so a
 * "Protect…" and a "Sign…" button sat at the bottom of every open document whether or not the
 * user had chosen anything. That is P3.7's own finding one row over: a surface that is always
 * present is a surface the user must learn to ignore. Both tools already have catalogue cards
 * (`protect`, `certificate`), so the buttons were a second route to the same dialogs — clutter,
 * not capability.
 *
 * ## What must survive, and why this file guards both directions
 *
 * `SignatureBadgeChip` is a *report*, not an action. D-SG7 requires the badge to be **rendered**,
 * not merely computed: a signature the user cannot see is a check they cannot benefit from. The
 * row can be "fixed" by deleting too much, so one case asserts the badge is still on screen with
 * no tool chosen, and its mutation removes the badge.
 *
 * The two signing verbs stay in their own tools. `SignDialog` is P3.3's *cryptographic* flow and
 * `FillSignPanel` is the *visual* signature; `docs/P3.3a-fill-and-sign-DESIGN.md` §10.2 says the
 * one thing that must never happen is the two appearing adjacent in a way that invites reading
 * the visual label as a verdict. The `certificate` card therefore opens Sign's own panel, not the
 * Fill & Sign panel, and one case pins that the Fill & Sign panel does not carry a "Sign…" control.
 *
 * ## Why this mounts the application and clicks
 *
 * A source-text check that `App.tsx` no longer mentions `<ProtectAction>` would pass on a build
 * where the button moved somewhere unreachable. Reachability is a mounted test (design rule 2),
 * so every case drives `Root`, opens the document the way a user does, and reads the
 * accessibility tree.
 *
 * ## The mutations this is written against
 *
 * (a) Re-mount `ProtectAction` unconditionally in `App`'s document row → the "no tool chosen"
 *     case dies: a "Protect…" button is on screen with nothing summoned.
 * (b) Remove `<SignatureBadgeChip>` from the document view → the badge case dies, which is the
 *     "fixed by deleting too much" direction this row warns about.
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

// Home lists recent document titles too, so a library click is scoped to the sidebar.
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

/** A mounted shell holding one document, with every read the viewer and providers make. */
function shellWithDocument(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => []);
  fake.on("list_form_fields", () => []);
  fake.on("redact_marks", () => []);
  fake.on("get_index_status", () => null);
  fake.on("get_index_trace_path", () => "/tmp/index.log");
  fake.on("get_page_text_runs", () => []);
  fake.on("get_document_page_count", () => 3);
  fake.on("get_document_page_render", () => ({
    page: 0,
    width: 612,
    height: 792,
    pngBase64: "",
  }));
  fake.on("compress_availability", () => null);
  fake.on("signature_badge", () => ({
    badge: "unsigned",
    lines: ["this document carries no signature"],
    isGreen: false,
    certificationLevel: null,
  }));
  fake.on("list_signing_certificates", () => ({ certificates: [], skipped: [] }));
  fake.on("list_signature_fields", () => []);
  fake.on("signing_ceremony", () => ({
    documentId: "maastricht",
    state: "unsigned",
    pfxPath: null,
    storeCertificateDerHex: null,
    certificationLevel: null,
    reason: null,
    location: null,
    signedPath: null,
    lastFailure: null,
    updatedAt: 0,
  }));
  fake.on("begin_signing_ceremony", (args: Record<string, unknown>) => ({
    documentId: "maastricht",
    state: "partially-signed",
    pfxPath: args.pfxPath ?? null,
    storeCertificateDerHex: args.storeCertificateDerHex ?? null,
    certificationLevel: args.certificationLevel ?? null,
    reason: args.reason ?? null,
    location: args.location ?? null,
    signedPath: null,
    lastFailure: null,
    updatedAt: 1,
  }));
  fake.on("list_trust_anchors", () => []);
  fake.on("list_trust_crls", () => []);
  return fake;
}

/** Opens the document through the row a user actually clicks. */
async function openDocument() {
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() =>
    expect(screen.getByRole("region", { name: "Editing tools" })).toBeInTheDocument(),
  );
}

/** The tool-settings region: the one mount point a summoned tool owns (P3.7.1). */
const settings = () => screen.getByRole("region", { name: "Tool settings" });

/** The catalogue grid, by the accessible name given to its `<ul>`. */
const grid = () => screen.getByRole("list", { name: "Tool catalogue" });

/** Opens the catalogue through the tab a user clicks. */
function openCatalogue() {
  fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
}

describe("P3.7d D-4: Protect and Sign are summoned from the catalogue, not always on screen", () => {
  it("shows neither action with no tool chosen, and still renders the signature badge", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // The complaint, exactly: with the document open and nothing chosen, the file-level actions
    // are not on screen. Asked screen-wide, not within the row: a button moved to a second
    // unconditional mount is the same always-on surface in a different place.
    expect(screen.queryByRole("button", { name: "Protect…" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Sign…" })).toBeNull();

    // And the badge is still rendered. It is a report, not an action, and D-SG7 requires it to be
    // visible rather than merely computed -- this is the assertion that stops the row being
    // "fixed" by deleting the badge along with the buttons.
    expect(await screen.findByRole("button", { name: "unsigned" })).toBeInTheDocument();
  });

  it("summons Protect's dialog from the Protect a PDF card", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // Precondition, asserted: the trigger is not on screen before the card is chosen.
    expect(screen.queryByRole("button", { name: "Protect…" })).toBeNull();

    openCatalogue();
    fireEvent.click(within(grid()).getByRole("button", { name: "Protect a PDF" }));

    // The trigger appears inside the panel host -- the tool owns its panel, not the row.
    const trigger = await within(settings()).findByRole("button", { name: "Protect…" });

    // The dialog itself is not on screen until the trigger is pressed; that press is what the
    // catalogue card makes possible.
    expect(screen.queryByRole("group", { name: "Protect with password" })).toBeNull();
    fireEvent.click(trigger);
    expect(await screen.findByRole("group", { name: "Protect with password" })).toBeInTheDocument();
  });

  it("summons Sign's dialog from the Use a certificate card", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();
    expect(screen.queryByRole("button", { name: "Sign…" })).toBeNull();

    openCatalogue();
    fireEvent.click(within(grid()).getByRole("button", { name: "Use a certificate" }));

    const trigger = await within(settings()).findByRole("button", { name: "Sign…" });
    expect(screen.queryByRole("dialog", { name: "Sign document" })).toBeNull();
    fireEvent.click(trigger);
    expect(await screen.findByRole("dialog", { name: "Sign document" })).toBeInTheDocument();
  });

  it("keeps Sign out of the Fill & Sign panel, whose signature is a visual one", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    openCatalogue();
    fireEvent.click(within(grid()).getByRole("button", { name: "Fill & Sign" }));

    await waitFor(() =>
      expect(screen.getByRole("button", { name: /place a signature/i })).toBeInTheDocument(),
    );

    // §10.2: the visual label must not sit beside a cryptographic control, or the user reads the
    // one as a verdict on the other. The two tools own separate panels for that reason.
    expect(within(settings()).queryByRole("button", { name: "Sign…" })).toBeNull();
    expect(within(settings()).getByText(/not a digital signature/i)).toBeInTheDocument();
  });
});
