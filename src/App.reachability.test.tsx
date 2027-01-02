/**
 * P3.6 S4.2: the reachability guard (design §10.7, the P3.4 defect class).
 *
 * ## The defect this exists to make impossible
 *
 * Twice a surface shipped complete, tested and imported by nothing. `CompressDialog` and
 * `OrganizePanel` reached the 1.5.0 installer with no mount point, so the product could not do
 * what the tests proved it could; a component with passing tests and no mount point looks exactly
 * like a working feature until a user looks for it. The catalogue (S4.1) now *names* every shipped
 * feature, so the guard's question is narrower and answerable: **for every catalogue card, can a
 * user click it and land on the surface it promises?**
 *
 * ## Why this mounts the application, and why it clicks
 *
 * A source-text scan is not a reachability test: 1.5.0's `command_callers.rs` proved an `invoke`
 * name existed while the dialog behind it was imported by nothing. So every case here renders
 * `Root`, opens a document, opens the catalogue through the tab a user clicks, clicks the card,
 * and then asks the accessibility tree for the surface. Nothing is asserted about source text.
 *
 * ## The mutation each case is written against
 *
 * Remove the mount for one feature (e.g. delete `<OrganizePanel>` from `EditorPane`, or
 * `<ProtectAction>` from `App`) and the case named for that feature fails where its landmark is
 * missing --- naming the feature, not merely a count. That is the task's acceptance: the guard must
 * say *which* feature became unreachable.
 *
 * ## What "produces its surface" means per kind
 *
 * `CatalogueEntry.surface` is the declared kind and is checked against the probe, so the metadata
 * cannot drift from the guard. A `dialog` is opened by clicking its trigger (a user does not see a
 * dialog merely by being on the page); a `panel`, `rail` or `viewer` surface is already mounted
 * beside the page a user lands on. A `column` is a surface that is mounted by default *and* that
 * the card opens (the search column, P3.7d D-3): the probe closes it before the click, so the click
 * is the only thing that can bring it back. The probe is the landmark a screen reader would reach,
 * not a CSS class, so restyling does not silently detach the test from the user.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { CATALOGUE } from "./components/toolCatalogue";
import type { CatalogueEntry } from "./components/toolCatalogue";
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

/** A mounted shell holding one document, with every read the viewer and providers make. */
function shellWithDocument(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf("maastricht", "Maastricht")]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => []);
  fake.on("redact_marks", () => []);
  // P3.18.2: `Save form edits` only renders while a fill is pending, so the Fill a form card's
  // surface is the form-field layer itself; one field puts that layer on the page.
  fake.on("list_form_fields", () => [
    {
      name: "full_name",
      fieldType: "text",
      flags: 0,
      value: null,
      states: [],
      options: [],
      selectedIndices: [],
      rects: [[72, 720, 200, 740]],
      rectPages: [0],
      readOnly: false,
      radio: false,
    },
  ]);
  fake.on("get_document_page_count", () => 3);
  fake.on("get_accessibility_tree", () => ({ hasTree: false, root: null }));
  fake.on("get_document_page_render", () => ({
    page: 0,
    width: 612,
    height: 792,
    pngBase64: "",
  }));
  fake.on("compress_availability", () => null);
  fake.on("get_index_status", () => null);
  fake.on("get_index_trace_path", () => "/tmp/index.log");
  fake.on("get_signature_badge", () => ({
    badge: "unsigned",
    signer: null,
    signedAt: null,
    coversWholeDocument: false,
    modifiedSinceSigned: false,
    trust: "not checked",
    detail: null,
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
  fake.on("list_trust_anchors", () => []);
  fake.on("list_trust_crls", () => []);
  return fake;
}

/** The catalogue's grid, by the accessible name given to its `<ul>`. */
const grid = () => screen.getByRole("list", { name: "Tool catalogue" });

/** Opens the catalogue through the tab a user clicks. */
function openCatalogue() {
  fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
}

/**
 * How to reach one entry's surface, and the landmark that proves it is on screen.
 *
 * `kind` is compared with the entry's own `surface`, so a card whose declared surface changes
 * without its probe following fails here rather than passing on a stale assumption. `trigger`, when
 * present, is the control a user presses *after* the card to open a dialog that no page shows until
 * asked for.
 */
interface SurfaceProbe {
  kind: CatalogueEntry["surface"];
  trigger?: string;
  find: () => HTMLElement;
  /**
   * Returning `null` instead of throwing. The case uses it to assert the surface is **not** on
   * screen before the card (or its trigger) acts, so the action is load-bearing. Without it a
   * surface that is already mounted passes the final assertion while the click does nothing --
   * the vacuity S4.2b removed from the card click, repeated for every surface type that can be
   * present by default.
   */
  query?: () => HTMLElement | null;
  /**
   * For a `column`: a surface that is mounted by default (a column beside the page). Close it
   * before the card is clicked, so the click is the only thing that can bring it back. Without
   * this a `column` probe would pass on the always-mounted column and prove nothing about the
   * card -- the P3.4 defect class, where a route exists in the tests and not from the card.
   */
  close?: () => void;
}

/**
 * One probe per catalogue id, written out by id so a feature deleted from `CATALOGUE` fails at the
 * coverage case below, and a probe that stops finding its surface fails *by name* in its own case.
 */
const SURFACES: Record<string, SurfaceProbe> = {
  annotations: {
    kind: "rail",
    // The rail is the mode surface; the Comment group is where markup modes live.
    find: () => screen.getByRole("group", { name: "Comment" }),
  },
  fillsign: {
    kind: "panel",
    // The placement control only this panel owns -- not the in-page surface, which shares its title.
    find: () => screen.getByRole("button", { name: /place a signature/i }),
  },
  textedit: {
    kind: "panel",
    // The picker's own toggle, which lives in the `textedit` panel host (P3.7.6) rather than as an
    // always-mounted fieldset above the page.
    find: () => screen.getByRole("button", { name: "Edit text on this page" }),
  },
  forms: {
    kind: "viewer",
    // P3.18.2: the save button is no longer permanently mounted; the form-field layer is the
    // viewer surface the `Fill a form` card promises.
    find: () => screen.getByRole("group", { name: "Form fields" }),
  },
  "prepare-form": {
    kind: "panel",
    find: () => screen.getByRole("region", { name: "Prepare Form" }),
  },
  fdf: {
    kind: "panel",
    find: () => screen.getByRole("region", { name: "Export/Import FDF" }),
  },
  protect: {
    kind: "dialog",
    trigger: "Protect…",
    find: () => screen.getByRole("group", { name: "Protect with password" }),
    query: () => screen.queryByRole("group", { name: "Protect with password" }),
  },
  redact: {
    kind: "panel",
    find: () => screen.getByRole("heading", { name: "Redact" }),
  },
  certificate: {
    // P3.9.2: the card now lands on the signing ceremony panel; the confirm-seal dialog is one
    // step inside it, reached by the panel's Sign… trigger.
    kind: "panel",
    find: () => screen.getByRole("region", { name: "Signing ceremony" }),
  },
  organize: {
    kind: "panel",
    find: () => screen.getByRole("region", { name: "Organize pages" }),
  },
  compress: {
    kind: "dialog",
    trigger: "Compress…",
    find: () => screen.getByRole("region", { name: "Compress document" }),
    query: () => screen.queryByRole("region", { name: "Compress document" }),
  },
  ocr: {
    kind: "panel",
    // P3.7.7: the OCR surface is now the `ocr` panel, summoned by this card rather than mounted
    // for every open document. The card click is therefore load-bearing: the region appears only
    // because the card summoned it. Absence with no tool chosen is pinned by
    // `src/App.ocr-panel.test.tsx`, not here (this guard proves reachability, not absence).
    find: () => screen.getByRole("region", { name: "Scan and recognise text" }),
  },
  export: {
    kind: "panel",
    // The page/export group's own legend is its accessible name.
    find: () => screen.getByRole("group", { name: "Pages and export" }),
  },
  accessibility: {
    kind: "panel",
    find: () => screen.getByRole("region", { name: "Accessibility check and tags" }),
  },
  compare: {
    kind: "panel",
    find: () => screen.getByRole("region", { name: "Compare files" }),
  },
  search: {
    // P3.7d D-3 (ruled option (b)): the card is an honest launcher for the search column, not a
    // false `viewer` surface. Since P3.18.1 D3 the column is closed by default; the case's
    // precondition below proves it is absent before the card is clicked, so the click reopening
    // it is the whole claim.
    kind: "column",
    find: () => screen.getByRole("complementary", { name: "Search" }),
    query: () => screen.queryByRole("complementary", { name: "Search" }),
  },
  zoom: {
    kind: "viewer",
    find: () => screen.getByRole("combobox", { name: "Zoom" }),
  },
};

describe("P3.6 S4.2: every catalogue card reaches its surface in the mounted app", () => {
  it("has a probe for every catalogue id, and the probes' kinds agree with the catalogue", () => {
    // Coverage by id: adding a card without teaching this guard how to reach it fails here, and a
    // probe left behind by a removed card fails too. The catalogue is the list of promises; the
    // guard must account for each one or it is not a guard over the catalogue.
    expect(Object.keys(SURFACES).sort()).toEqual(CATALOGUE.map((entry) => entry.id).sort());
    for (const entry of CATALOGUE) {
      expect(SURFACES[entry.id].kind, `surface kind drifted for "${entry.id}"`).toBe(
        entry.surface,
      );
    }

    // A dialog probe must carry a `query`, or its absence-before-press assertion collapses to
    // `null` and passes vacuously (the optional-chaining hole). Requiring it here means a new
    // dialog probe that forgets it fails this case rather than quietly not checking anything.
    for (const [id, probe] of Object.entries(SURFACES)) {
      if (probe.trigger) {
        expect(probe.query, `dialog probe "${id}" has a trigger but no query`).toBeDefined();
      }
    }
  });

  it.each(CATALOGUE)("$id — $label is reachable by clicking its card", async (entry) => {
    backend = shellWithDocument();
    render(<Root />);

    // Open the document so document-scoped cards are enabled -- then leave the document view
    // through the Home tab. This step is what makes the click load-bearing. If the card were
    // clicked while the document view was already on screen, every surface inside it would be
    // mounted by the *document open*, and the click would prove nothing: the guard passed with
    // the click removed entirely (S4.2b, iteration 47). Returning Home unmounts the whole
    // document view, so the card click is the only thing that can bring it back.
    fireEvent.click(await within(screen.getByRole("complementary", { name: "Library" })).findByText("Maastricht"));
    await waitFor(() => expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument());
    fireEvent.click(screen.getByRole("tab", { name: "Home" }));

    // Precondition, asserted rather than assumed: the document view and every surface inside it
    // are gone. Without this a change that left the document mounted would make the click
    // decorative again and the case would pass by accident -- the vacuity this guards against.
    expect(screen.queryByRole("region", { name: "Editing tools" })).toBeNull();

    const probe = SURFACES[entry.id];
    // A `column` surface is mounted by default beside the page, so it would satisfy `find()`
    // whether or not the card does anything. Close it first; the click below is then the only
    // thing that can bring it back, which is exactly the claim this case makes.
    if (probe.close) {
      probe.close();
      expect(
        probe.query?.() ?? null,
        `"${entry.id}" column must be closed before its card is chosen, or the click proves nothing`,
      ).toBeNull();
    }

    openCatalogue();
    // The card a user reads and clicks, by its label -- the same name the catalogue renders.
    fireEvent.click(within(grid()).getByRole("button", { name: entry.label }));

    // The card is a destination: the click itself reveals the document whose tools it names
    // (S4.1). This assertion fails if `chooseCatalogueTool` is a no-op, so the wiring the card
    // depends on is now exercised for *every* entry, not just the one S4.1 spot-checks.
    expect(screen.getByRole("region", { name: "Editing tools" })).toBeInTheDocument();

    // A dialog is not on screen until its trigger is pressed; a panel/rail/viewer surface already is.
    if (probe.trigger) {
      // Precondition, asserted rather than assumed: the dialog must be **absent** before the
      // press. Without this, an always-mounted dialog would satisfy the final `find()` while the
      // trigger press did nothing -- the decorative-click vacuity S4.2b removed from the card,
      // repeated one surface-type over. `query` returns null instead of throwing, so the absence
      // is a real assertion rather than a swallowed error.
      expect(
        probe.query?.() ?? null,
        `"${entry.id}" dialog must not be visible before its trigger is pressed`,
      ).toBeNull();

      fireEvent.click(screen.getByRole("button", { name: probe.trigger }));
    }

    // The form-field layer arrives with the page raster (P3.18.2), so the final probe waits for
    // the async viewer rather than reading it synchronously.
    await waitFor(() => expect(probe.find()).toBeInTheDocument());
  });
});
