import { useCallback, useState } from "react";
import { createFormField, toAppError } from "../api/invoke";
import type { FormFieldAuthorType, FillResult } from "../api/types";

const FIELD_TYPES: { value: FormFieldAuthorType; label: string }[] = [
  { value: "text", label: "Text" },
  { value: "checkbox", label: "Checkbox" },
  { value: "radio", label: "Radio group" },
  { value: "list", label: "List box" },
  { value: "dropdown", label: "Dropdown" },
  { value: "signature", label: "Signature" },
  { value: "barcode-qr", label: "QR barcode" },
  { value: "barcode-pdf417", label: "PDF417 barcode" },
];

function needsOptions(fieldType: FormFieldAuthorType): boolean {
  return fieldType === "radio" || fieldType === "list" || fieldType === "dropdown";
}

function isBarcode(fieldType: FormFieldAuthorType): boolean {
  return fieldType === "barcode-qr" || fieldType === "barcode-pdf417";
}

/**
 * The "Prepare Form" panel (P3.12.2).
 *
 * A user creates a real AcroForm field by naming it, choosing one of the six types, giving its
 * position and size in PDF points, marking whether it is required, and asking the backend to write
 * it. The backend writes a new sibling copy through the edited-copy discipline; the panel shows
 * the copy's path and the fields re-read from it, so the confirmation is the file's answer rather
 * than the form's inputs.
 */
export function PrepareFormPanel({
  documentId,
  page,
}: {
  documentId: string | null;
  page: number;
}) {
  const [name, setName] = useState("");
  const [fieldType, setFieldType] = useState<FormFieldAuthorType>("text");
  const [options, setOptions] = useState("Option 1\nOption 2");
  const [data, setData] = useState("");
  const [x, setX] = useState("72");
  const [y, setY] = useState("700");
  const [width, setWidth] = useState("160");
  const [height, setHeight] = useState("24");
  const [required, setRequired] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [created, setCreated] = useState<FillResult | null>(null);

  const submit = useCallback(async () => {
    if (!documentId) return;
    const trimmed = name.trim();
    if (!trimmed) {
      setCreated(null);
      setError("The field needs a name.");
      return;
    }
    const left = Number(x);
    const bottom = Number(y);
    const w = Number(width);
    const h = Number(height);
    if (![left, bottom, w, h].every(Number.isFinite)) {
      setCreated(null);
      setError("Enter numbers for the position and size.");
      return;
    }
    const barcodeData = data.trim();
    if (isBarcode(fieldType) && !barcodeData) {
      setCreated(null);
      setError("The barcode needs data to encode.");
      return;
    }
    const list = needsOptions(fieldType)
      ? options
          .split(/[\n,]/)
          .map((option) => option.trim())
          .filter(Boolean)
      : [];
    setBusy(true);
    setError(null);
    try {
      const result = await createFormField(documentId, {
        name: trimmed,
        fieldType,
        page,
        rect: [left, bottom, left + w, bottom + h],
        required,
        options: list,
        ...(isBarcode(fieldType) ? { data: barcodeData } : {}),
      });
      setCreated(result);
    } catch (caught) {
      setCreated(null);
      setError(toAppError(caught).message);
    } finally {
      setBusy(false);
    }
  }, [documentId, name, fieldType, options, data, x, y, width, height, required, page]);

  if (!documentId) {
    return (
      <section className="prepare-form-panel" role="region" aria-label="Prepare Form">
        <h3>Prepare Form</h3>
        <p className="muted">Open a document to add a form field.</p>
      </section>
    );
  }

  const createdNames = created?.fields.map((field) => field.name).join(", ") || name.trim();

  return (
    <section className="prepare-form-panel" role="region" aria-label="Prepare Form">
      <h3>Prepare Form</h3>
      <p className="muted">
        Create a form field and save it as a real AcroForm field in a new copy of the document.
      </p>

      <label>
        Field name
        <input type="text" value={name} onChange={(event) => setName(event.target.value)} />
      </label>
      <label>
        Field type
        <select
          value={fieldType}
          onChange={(event) => setFieldType(event.target.value as FormFieldAuthorType)}
        >
          {FIELD_TYPES.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </select>
      </label>
      {needsOptions(fieldType) ? (
        <label>
          Options
          <textarea value={options} onChange={(event) => setOptions(event.target.value)} />
        </label>
      ) : null}
      {isBarcode(fieldType) ? (
        <label>
          Barcode data
          <input type="text" value={data} onChange={(event) => setData(event.target.value)} />
        </label>
      ) : null}

      <fieldset className="prepare-form-geometry">
        <legend>Position and size (points)</legend>
        <label>
          X
          <input type="number" value={x} onChange={(event) => setX(event.target.value)} />
        </label>
        <label>
          Y
          <input type="number" value={y} onChange={(event) => setY(event.target.value)} />
        </label>
        <label>
          Width
          <input type="number" value={width} onChange={(event) => setWidth(event.target.value)} />
        </label>
        <label>
          Height
          <input type="number" value={height} onChange={(event) => setHeight(event.target.value)} />
        </label>
      </fieldset>

      <label>
        <input
          type="checkbox"
          checked={required}
          onChange={(event) => setRequired(event.target.checked)}
        />
        Required
      </label>

      <button type="button" onClick={() => void submit()} disabled={busy}>
        {busy ? "Creating…" : "Create field"}
      </button>

      {error ? (
        <p className="prepare-form-error muted" role="alert">
          {error}
        </p>
      ) : null}
      {created ? (
        <p className="prepare-form-status muted" role="status">
          Created {createdNames} in {created.path}
        </p>
      ) : null}
    </section>
  );
}
