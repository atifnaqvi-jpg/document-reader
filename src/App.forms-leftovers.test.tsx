/**
 * P3.12: forms & signing leftovers.
 *
 * Mounted-App tests for P3.12.1 (image Fill & Sign) and P3.12.2 (form field authoring). Each
 * feature is reached the way a user reaches it: All tools -> Fill & Sign -> Image, pick a PNG,
 * place it on the page, and read the placed mark; and All tools -> Prepare Form, name the field,
 * set its position, size and required flag, and create it. The label wording is the Q3-approved
 * sentence and the image must never carry a cryptographic badge (D-F8 / I-F6).
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { installFakeBackend, type FakeBackend } from "./test/tauri";
import type { Annotation, FormField, LibraryEntry } from "./api/types";
import { VISUAL_SIGNATURE_LABEL } from "./state/fillsign";

let backend: FakeBackend | null = null;

afterEach(() => {
  backend?.teardown();
  backend = null;
});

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

const PNG_BYTES = new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10, 1, 2, 3, 4]);

function expectedBase64(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes));
}

/** A mounted shell whose annotation table is real enough to re-render after a placement. */
function shellWithDocument(): FakeBackend {
  const rows: Annotation[] = [];
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => rows);
  fake.on("list_form_fields", () => []);
  fake.on("redact_marks", () => []);
  fake.on("get_page_text_runs", () => []);
  fake.on("get_document_page_count", () => 3);
  fake.on("get_document_page_render", (args) => ({
    page: args.page as number,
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
  fake.on("add_annotation", (args) => {
    const row: Annotation = {
      id: `ann-${rows.length + 1}`,
      documentId: "maastricht",
      page: args.page as number,
      kind: args.kind as Annotation["kind"],
      data: args.data as string,
      text: (args.text as string | null) ?? null,
      createdAt: 1,
      modifiedAt: 1,
    };
    rows.push(row);
    return row;
  });
  return fake;
}

const library = () => screen.getByRole("complementary", { name: "Library" });
const settings = () => screen.getByRole("region", { name: "Tool settings" });
const grid = () => screen.getByRole("list", { name: "Tool catalogue" });

async function openDocument() {
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
}

function openFillSign() {
  fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
  fireEvent.click(within(grid()).getByRole("button", { name: "Fill & Sign" }));
  fireEvent.click(within(settings()).getByRole("radio", { name: /image/i }));
}

function openPrepareForm() {
  fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
  fireEvent.click(within(grid()).getByRole("button", { name: "Prepare Form" }));
}

function openFdfPanel() {
  fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
  fireEvent.click(within(grid()).getByRole("button", { name: "Export/Import FDF" }));
}

function textField(overrides: Partial<FormField> = {}): FormField {
  return {
    name: "customer_name",
    fieldType: "Tx",
    flags: 2,
    value: null,
    states: [],
    options: [],
    selectedIndices: [],
    rects: [[100, 600, 300, 630]],
    rectPages: [0],
    readOnly: false,
    radio: false,
    ...overrides,
  };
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

describe("P3.12.1 — image Fill & Sign", () => {
  it("places a PNG overlay on the page with the permanent label and no cryptographic badge", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    openFillSign();
    const fileInput = within(settings()).getByLabelText(/signature image/i);
    const file = new File([PNG_BYTES], "signature.png", { type: "image/png" });
    fireEvent.change(fileInput, { target: { files: [file] } });

    expect(await within(settings()).findByAltText("signature image preview")).toBeInTheDocument();
    expect(within(settings()).getByTestId("fillsign-image-label")).toHaveTextContent(
      VISUAL_SIGNATURE_LABEL,
    );

    fireEvent.click(within(settings()).getByRole("button", { name: /place a signature/i }));
    const surface = screen.getByTestId("fillsign-surface");
    pointer(surface, "pointerdown", 100, 300);
    pointer(surface, "pointermove", 250, 380);
    pointer(surface, "pointerup", 250, 380);

    await waitFor(() => expect(backend!.callsTo("add_annotation")).toHaveLength(1));
    // The placed image is visible at once, while the placement surface is still mounted
    // (hand test 2026-12-27: it only appeared after "Stop placing").
    expect(await screen.findByTestId("image-signature-mark")).toBeInTheDocument();
    const call = backend!.callsTo("add_annotation")[0];
    expect(call.kind).toBe("image");
    const blob = JSON.parse(call.data as string) as {
      visualSignature?: boolean;
      rect?: number[];
      image?: { mime?: string; data?: string };
    };
    expect(blob.visualSignature).toBe(true);
    expect(blob.rect).toHaveLength(4);
    expect(blob.image?.mime).toBe("image/png");
    expect(blob.image?.data).toBe(expectedBase64(PNG_BYTES));

    // Stop placing so the page overlay (not the placement surface) is mounted.
    fireEvent.click(within(settings()).getByRole("button", { name: /stop placing/i }));

    const mark = await screen.findByTestId("image-signature-mark");
    const image = within(mark).getByRole("img", { name: "image signature" });
    expect(image.getAttribute("src")).toBe(
      `data:image/png;base64,${expectedBase64(PNG_BYTES)}`,
    );
    expect(within(mark).getByTestId("visual-signature-label")).toHaveTextContent(
      VISUAL_SIGNATURE_LABEL,
    );

    // No cryptographic verdict: the document's badge stays unsigned, and the overlay is not a
    // green/valid badge.
    expect(document.querySelector(".sig-badge--valid")).toBeNull();
    const badge = document.querySelector(".sig-badge");
    expect(badge?.getAttribute("data-state")).toBe("unsigned");
    expect(mark.closest(".sig-badge-wrap")).toBeNull();
  });

  it("refuses a non-PNG/JPEG file and a placement with no image chosen", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    openFillSign();
    const gif = new File([new Uint8Array([71, 73, 70, 56, 57, 97])], "sig.gif", {
      type: "image/gif",
    });
    fireEvent.change(within(settings()).getByLabelText(/signature image/i), {
      target: { files: [gif] },
    });
    expect(
      await within(settings()).findByText(/only png and jpeg/i),
    ).toBeInTheDocument();
    expect(within(settings()).queryByAltText("signature image preview")).toBeNull();

    fireEvent.click(within(settings()).getByRole("button", { name: /place a signature/i }));
    const surface = screen.getByTestId("fillsign-surface");
    pointer(surface, "pointerdown", 100, 300);
    pointer(surface, "pointermove", 250, 380);
    pointer(surface, "pointerup", 250, 380);

    expect(await screen.findByTestId("page-toast")).toHaveTextContent(/choose a png or jpeg/i);
    expect(backend.callsTo("add_annotation")).toHaveLength(0);
  });
});

describe("P3.12.2 — form field authoring", () => {
  it("creates a required text field through Prepare Form and shows the saved copy", async () => {
    backend = shellWithDocument();
    backend.on("create_form_fields", () => ({
      path: "/books/maastricht-edited.pdf",
      fields: [textField()],
    }));
    render(<Root />);
    await openDocument();

    openPrepareForm();
    const panel = await screen.findByRole("region", { name: "Prepare Form" });

    fireEvent.change(within(panel).getByLabelText("Field name"), {
      target: { value: "customer_name" },
    });
    fireEvent.change(within(panel).getByLabelText("X"), { target: { value: "100" } });
    fireEvent.change(within(panel).getByLabelText("Y"), { target: { value: "600" } });
    fireEvent.change(within(panel).getByLabelText("Width"), { target: { value: "200" } });
    fireEvent.change(within(panel).getByLabelText("Height"), { target: { value: "30" } });
    fireEvent.click(within(panel).getByLabelText("Required"));
    fireEvent.click(within(panel).getByRole("button", { name: "Create field" }));
    // Pending only: nothing is written until Save form (hand test 2026-12-27, Q4 option a).
    expect(backend!.callsTo("create_form_fields")).toHaveLength(0);
    fireEvent.click(within(panel).getByRole("button", { name: "Save form" }));

    await waitFor(() => expect(backend!.callsTo("create_form_fields")).toHaveLength(1));
    expect(backend!.callsTo("create_form_fields")[0]).toEqual({
      documentId: "maastricht",
      fields: [
        {
          name: "customer_name",
          fieldType: "text",
          page: 0,
          rect: [100, 600, 300, 630],
          required: true,
          options: [],
        },
      ],
    });

    expect(await within(panel).findByRole("status")).toHaveTextContent(
      "/books/maastricht-edited.pdf",
    );
    expect(within(panel).getByRole("status")).toHaveTextContent("customer_name");
  });

  it("offers the eight field types and sends options for a radio group", async () => {
    backend = shellWithDocument();
    backend.on("create_form_fields", () => ({
      path: "/books/maastricht-edited.pdf",
      fields: [textField({ name: "color", fieldType: "Btn", states: ["Red", "Blue"], radio: true })],
    }));
    render(<Root />);
    await openDocument();

    openPrepareForm();
    const panel = await screen.findByRole("region", { name: "Prepare Form" });
    const type = within(panel).getByLabelText("Field type");
    expect(within(type).getAllByRole("option").map((option) => option.textContent?.trim())).toEqual([
      "Text",
      "Checkbox",
      "Radio group",
      "List box",
      "Dropdown",
      "Signature",
      "QR barcode",
      "PDF417 barcode",
    ]);

    fireEvent.change(within(panel).getByLabelText("Field name"), {
      target: { value: "color" },
    });
    fireEvent.change(type, { target: { value: "radio" } });
    fireEvent.change(within(panel).getByLabelText("Options"), {
      target: { value: "Red\nBlue" },
    });
    fireEvent.click(within(panel).getByRole("button", { name: "Create field" }));
    fireEvent.click(within(panel).getByRole("button", { name: "Save form" }));

    await waitFor(() => expect(backend!.callsTo("create_form_fields")).toHaveLength(1));
    const call = backend!.callsTo("create_form_fields")[0] as unknown as {
      fields: { fieldType: string; options: string[] }[];
    };
    expect(call.fields[0].fieldType).toBe("radio");
    expect(call.fields[0].options).toEqual(["Red", "Blue"]);
  });

  it("refuses a field with no name without calling the backend", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    openPrepareForm();
    const panel = await screen.findByRole("region", { name: "Prepare Form" });
    fireEvent.click(within(panel).getByRole("button", { name: "Create field" }));

    expect(await within(panel).findByRole("alert")).toHaveTextContent(/needs a name/i);
    expect(backend.callsTo("create_form_field")).toHaveLength(0);
  });
});

describe("P3.12.3 — barcode fields", () => {
  it("creates a QR barcode field with its data through Prepare Form", async () => {
    backend = shellWithDocument();
    backend.on("create_form_fields", () => ({
      path: "/books/maastricht-edited.pdf",
      fields: [
        textField({
          name: "qr_shipment",
          value: "https://example.test/form",
          flags: 3,
          readOnly: true,
          barcode: "qr",
        }),
      ],
    }));
    render(<Root />);
    await openDocument();

    openPrepareForm();
    const panel = await screen.findByRole("region", { name: "Prepare Form" });
    fireEvent.change(within(panel).getByLabelText("Field name"), {
      target: { value: "qr_shipment" },
    });
    fireEvent.change(within(panel).getByLabelText("Field type"), {
      target: { value: "barcode-qr" },
    });
    fireEvent.change(within(panel).getByLabelText("Barcode data"), {
      target: { value: "https://example.test/form" },
    });
    fireEvent.change(within(panel).getByLabelText("X"), { target: { value: "100" } });
    fireEvent.change(within(panel).getByLabelText("Y"), { target: { value: "550" } });
    fireEvent.change(within(panel).getByLabelText("Width"), { target: { value: "200" } });
    fireEvent.change(within(panel).getByLabelText("Height"), { target: { value: "80" } });
    fireEvent.click(within(panel).getByRole("button", { name: "Create field" }));
    fireEvent.click(within(panel).getByRole("button", { name: "Save form" }));

    await waitFor(() => expect(backend!.callsTo("create_form_fields")).toHaveLength(1));
    expect(backend!.callsTo("create_form_fields")[0]).toEqual({
      documentId: "maastricht",
      fields: [
        {
          name: "qr_shipment",
          fieldType: "barcode-qr",
          page: 0,
          rect: [100, 550, 300, 630],
          required: false,
          options: [],
          data: "https://example.test/form",
        },
      ],
    });

    expect(await within(panel).findByRole("status")).toHaveTextContent(
      "/books/maastricht-edited.pdf",
    );
    expect(within(panel).getByRole("status")).toHaveTextContent("qr_shipment");
  });

  it("creates a PDF417 barcode and refuses empty barcode data without invoking", async () => {
    backend = shellWithDocument();
    backend.on("create_form_fields", () => ({
      path: "/books/maastricht-edited.pdf",
      fields: [
        textField({
          name: "shipment",
          value: "DOCUPRO-2026-001",
          flags: 3,
          readOnly: true,
          barcode: "pdf417",
        }),
      ],
    }));
    render(<Root />);
    await openDocument();

    openPrepareForm();
    const panel = await screen.findByRole("region", { name: "Prepare Form" });
    fireEvent.change(within(panel).getByLabelText("Field type"), {
      target: { value: "barcode-pdf417" },
    });
    fireEvent.change(within(panel).getByLabelText("Field name"), {
      target: { value: "shipment" },
    });
    fireEvent.click(within(panel).getByRole("button", { name: "Create field" }));

    expect(await within(panel).findByRole("alert")).toHaveTextContent(/needs data/i);
    expect(backend.callsTo("create_form_fields")).toHaveLength(0);

    fireEvent.change(within(panel).getByLabelText("Barcode data"), {
      target: { value: "DOCUPRO-2026-001" },
    });
    fireEvent.click(within(panel).getByRole("button", { name: "Create field" }));
    fireEvent.click(within(panel).getByRole("button", { name: "Save form" }));

    await waitFor(() => expect(backend!.callsTo("create_form_fields")).toHaveLength(1));
    const call = backend!.callsTo("create_form_fields")[0] as unknown as {
      fields: { fieldType: string; data: string }[];
    };
    expect(call.fields[0].fieldType).toBe("barcode-pdf417");
    expect(call.fields[0].data).toBe("DOCUPRO-2026-001");
    expect(await within(panel).findByRole("status")).toHaveTextContent(
      "/books/maastricht-edited.pdf",
    );
  });
});

describe("P3.12.4 — auto-detect form fields", () => {
  it("proposes fields from the page and creates one only when the user accepts it", async () => {
    backend = shellWithDocument();
    backend.on("detect_form_fields", () => [
      {
        name: "customer_name",
        fieldType: "text",
        page: 0,
        rect: [180, 694, 380, 706],
        label: "Customer name:",
      },
      {
        name: "signature",
        fieldType: "signature",
        page: 0,
        rect: [140, 614, 340, 626],
        label: "Signature:",
      },
    ]);
    backend.on("create_form_fields", (args) => ({
      path: "/books/maastricht-edited.pdf",
      fields: [textField({ name: (args.fields as { name: string }[])[0].name })],
    }));
    render(<Root />);
    await openDocument();

    openPrepareForm();
    const panel = await screen.findByRole("region", { name: "Prepare Form" });

    fireEvent.click(within(panel).getByRole("button", { name: /detect fields/i }));
    await waitFor(() => expect(backend!.callsTo("detect_form_fields")).toHaveLength(1));
    expect(backend!.callsTo("detect_form_fields")[0]).toEqual({
      documentId: "maastricht",
      page: 0,
    });
    // Detection alone never creates anything.
    expect(backend.callsTo("create_form_fields")).toHaveLength(0);

    const proposals = within(panel).getByRole("list", { name: "Proposed fields" });
    const items = within(proposals).getAllByRole("listitem");
    expect(items).toHaveLength(2);
    expect(items[0]).toHaveTextContent("Customer name:");
    expect(items[1]).toHaveTextContent("Signature:");

    fireEvent.click(within(items[0]).getByRole("button", { name: /accept/i }));
    // Accepted fields join the pending list; Save form writes them in one copy.
    expect(backend.callsTo("create_form_fields")).toHaveLength(0);
    expect(within(panel).getByRole("list", { name: "Fields to save" })).toHaveTextContent(
      "customer_name",
    );
    fireEvent.click(within(panel).getByRole("button", { name: "Save form" }));
    await waitFor(() => expect(backend!.callsTo("create_form_fields")).toHaveLength(1));
    expect(backend!.callsTo("create_form_fields")[0]).toEqual({
      documentId: "maastricht",
      fields: [
        {
          name: "customer_name",
          fieldType: "text",
          page: 0,
          rect: [180, 694, 380, 706],
          required: false,
          options: [],
        },
      ],
    });
    expect(await within(panel).findByRole("status")).toHaveTextContent(
      "/books/maastricht-edited.pdf",
    );
  });

  it("reports that no fields were detected without offering an accept", async () => {
    backend = shellWithDocument();
    backend.on("detect_form_fields", () => []);
    render(<Root />);
    await openDocument();

    openPrepareForm();
    const panel = await screen.findByRole("region", { name: "Prepare Form" });
    fireEvent.click(within(panel).getByRole("button", { name: /detect fields/i }));

    expect(await within(panel).findByText(/no likely fillable areas/i)).toBeInTheDocument();
    expect(within(panel).queryByRole("list", { name: "Proposed fields" })).toBeNull();
    expect(backend.callsTo("create_form_fields")).toHaveLength(0);
  });
});

describe("P3.12.5 — FDF form-data import and export", () => {
  it("exports form field values as FDF through a save dialog and reports the count", async () => {
    backend = shellWithDocument();
    backend.on("export_fdf", () => ({
      contents: "%FDF-1.2\n1 0 obj\n<< /FDF << /Fields [ << /T (given) /V (Ada) >> ] >> >>\nendobj\n",
      exported: 1,
    }));
    backend.on("plugin:dialog|save", () => "/books/form-data.fdf");
    backend.on("save_fdf", () => null);
    render(<Root />);
    await openDocument();

    openFdfPanel();
    const panel = await screen.findByRole("region", { name: "Export/Import FDF" });
    fireEvent.click(within(panel).getByRole("button", { name: /export fdf/i }));

    await waitFor(() => expect(backend!.callsTo("save_fdf")).toHaveLength(1));
    expect(backend!.callsTo("export_fdf")[0]).toEqual({ documentId: "maastricht" });
    const [write] = backend!.callsTo("save_fdf");
    expect(write.path).toBe("/books/form-data.fdf");
    expect(String(write.contents)).toContain("%FDF-1.2");
    expect(await within(panel).findByRole("status")).toHaveTextContent("1 field value");
  });

  it("writes no FDF file and claims nothing when the save dialog is cancelled", async () => {
    backend = shellWithDocument();
    backend.on("export_fdf", () => ({ contents: "%FDF-1.2", exported: 0 }));
    backend.on("plugin:dialog|save", () => null);
    render(<Root />);
    await openDocument();

    openFdfPanel();
    const panel = await screen.findByRole("region", { name: "Export/Import FDF" });
    fireEvent.click(within(panel).getByRole("button", { name: /export fdf/i }));

    await waitFor(() => expect(backend!.callsTo("export_fdf")).toHaveLength(1));
    expect(backend!.callsTo("save_fdf")).toHaveLength(0);
    expect(within(panel).queryByRole("status")).toBeNull();
  });

  it("imports an FDF file, names the saved copy and reports skipped values", async () => {
    backend = shellWithDocument();
    backend.on("import_fdf", () => ({
      path: "/books/maastricht-imported.pdf",
      fields: [textField({ name: "given", value: "Ada" })],
      imported: 1,
      skipped: 1,
    }));
    render(<Root />);
    await openDocument();

    openFdfPanel();
    const panel = await screen.findByRole("region", { name: "Export/Import FDF" });
    const input = within(panel).getByLabelText(/import fdf/i) as HTMLInputElement;
    const file = new File(["%FDF-1.2\n"], "form-data.fdf", { type: "application/vnd.fdf" });
    fireEvent.change(input, { target: { files: [file] } });

    await waitFor(() => expect(backend!.callsTo("import_fdf")).toHaveLength(1));
    const call = backend!.callsTo("import_fdf")[0];
    expect(call.documentId).toBe("maastricht");
    expect(String(call.contents)).toContain("%FDF-1.2");
    expect(await within(panel).findByRole("status")).toHaveTextContent(
      "/books/maastricht-imported.pdf",
    );
    expect(within(panel).getByRole("status")).toHaveTextContent("1 skipped");
  });
});

describe("Prepare Form draw region (hand test 2026-12-27)", () => {
  it("draws a region on the page, keeps it visible and fills the position and size inputs", async () => {
    backend = shellWithDocument();
    backend.on("create_form_fields", () => ({
      path: "/books/maastricht-edited.pdf",
      fields: [textField()],
    }));
    render(<Root />);
    await openDocument();

    openPrepareForm();
    const panel = await screen.findByRole("region", { name: "Prepare Form" });
    fireEvent.click(within(panel).getByRole("button", { name: /draw region on page/i }));

    const surface = screen.getByTestId("prepare-form-surface");
    pointer(surface, "pointerdown", 100, 200);
    pointer(surface, "pointermove", 300, 260);
    pointer(surface, "pointerup", 300, 260);

    // The drawn box stays visible on the page ...
    expect(screen.getByTestId("prepare-form-region")).toBeInTheDocument();
    // ... the one-shot surface is gone ...
    expect(screen.queryByTestId("prepare-form-surface")).toBeNull();
    // ... and the panel's inputs mirror the box in PDF points (zoom 2, 396pt page).
    expect(within(panel).getByLabelText("X")).toHaveValue(50);
    expect(within(panel).getByLabelText("Y")).toHaveValue(266);
    expect(within(panel).getByLabelText("Width")).toHaveValue(100);
    expect(within(panel).getByLabelText("Height")).toHaveValue(30);

    // Create uses the drawn rect: the field joins the pending list, drawn with its name.
    fireEvent.change(within(panel).getByLabelText("Field name"), {
      target: { value: "customer_name" },
    });
    fireEvent.click(within(panel).getByRole("button", { name: "Create field" }));
    await waitFor(() => expect(screen.queryByTestId("prepare-form-region")).toBeNull());
    expect(screen.getByTestId("prepare-form-pending-label")).toHaveTextContent("customer_name");

    fireEvent.click(within(panel).getByRole("button", { name: "Save form" }));
    await waitFor(() => expect(backend!.callsTo("create_form_fields")).toHaveLength(1));
    const created = backend!.callsTo("create_form_fields")[0] as {
      fields: { rect: number[] }[];
    };
    expect(created.fields[0].rect).toEqual([50, 266, 150, 296]);
    await waitFor(() => expect(screen.queryAllByTestId("prepare-form-pending")).toHaveLength(0));
  });
});
