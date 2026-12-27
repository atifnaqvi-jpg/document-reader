import { useCallback, useEffect, useState } from "react";
import { createFormFields, detectFormFields, toAppError } from "../api/invoke";
import { useEditor } from "../state/EditorProvider";
import type { DetectedField, FormFieldAuthorType, FillResult, NewFormField } from "../api/types";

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
  const [proposals, setProposals] = useState<DetectedField[] | null>(null);
  const [detecting, setDetecting] = useState(false);
  const [detectError, setDetectError] = useState<string | null>(null);
  const {
    prepareFormDraw,
    setPrepareFormDraw,
    prepareFormRegion,
    setPrepareFormRegion,
    prepareFormPending,
    setPrepareFormPending,
  } = useEditor();

  // The drawn region is the geometry input: a drag on the page fills the same X/Y/W/H fields the
  // user could type into (hand test 2026-12-27).
  useEffect(() => {
    if (!prepareFormRegion) return;
    const [x0, y0, x1, y1] = prepareFormRegion.rect;
    setX(String(Math.round(x0)));
    setY(String(Math.round(y0)));
    setWidth(String(Math.round(x1 - x0)));
    setHeight(String(Math.round(y1 - y0)));
  }, [prepareFormRegion]);

  // "Create field" adds the field to the pending list drawn on the page; "Save form" writes
  // them all in ONE copy (hand test 2026-12-27, Q4 option a).
  const submit = useCallback(() => {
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
    const field: NewFormField = {
      name: trimmed,
      fieldType,
      page,
      rect: [left, bottom, left + w, bottom + h],
      required,
      options: list,
      ...(isBarcode(fieldType) ? { data: barcodeData } : {}),
    };
    setCreated(null);
    setError(null);
    setPrepareFormPending([...prepareFormPending, field]);
    setPrepareFormRegion(null);
  }, [
    documentId,
    name,
    fieldType,
    options,
    data,
    x,
    y,
    width,
    height,
    required,
    page,
    prepareFormPending,
    setPrepareFormPending,
    setPrepareFormRegion,
  ]);

  const saveForm = useCallback(async () => {
    if (!documentId || prepareFormPending.length === 0) return;
    setBusy(true);
    setError(null);
    try {
      const result = await createFormFields(documentId, prepareFormPending);
      setCreated(result);
      setPrepareFormPending([]);
    } catch (caught) {
      setCreated(null);
      setError(toAppError(caught).message);
    } finally {
      setBusy(false);
    }
  }, [documentId, prepareFormPending, setPrepareFormPending]);

  const removePending = useCallback(
    (index: number) => {
      setPrepareFormPending(prepareFormPending.filter((_, item) => item !== index));
    },
    [prepareFormPending, setPrepareFormPending],
  );

  const detect = useCallback(async () => {
    if (!documentId) return;
    setDetecting(true);
    setDetectError(null);
    try {
      setProposals(await detectFormFields(documentId, page));
    } catch (caught) {
      setProposals(null);
      setDetectError(toAppError(caught).message);
    } finally {
      setDetecting(false);
    }
  }, [documentId, page]);

  // An accepted proposal joins the same pending list; nothing is written until Save form.
  const accept = useCallback(
    (proposal: DetectedField) => {
      const field: NewFormField = {
        name: proposal.name,
        fieldType: proposal.fieldType,
        page: proposal.page,
        rect: proposal.rect,
        required: false,
        options: [],
      };
      setPrepareFormPending([...prepareFormPending, field]);
      setProposals((current) =>
        current ? current.filter((item) => item.name !== proposal.name) : current,
      );
    },
    [prepareFormPending, setPrepareFormPending],
  );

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

      <div className="prepare-form-detect">
        <button type="button" onClick={() => void detect()} disabled={detecting}>
          {detecting ? "Detecting…" : "Detect fields on this page"}
        </button>
        {detectError ? (
          <p className="prepare-form-error muted" role="alert">
            {detectError}
          </p>
        ) : null}
        {proposals !== null && proposals.length === 0 ? (
          <p className="prepare-form-detected muted" role="status">
            No likely fillable areas were found on this page.
          </p>
        ) : null}
        {proposals !== null && proposals.length > 0 ? (
          <ul className="prepare-form-proposals" aria-label="Proposed fields">
            {proposals.map((proposal) => (
              <li key={proposal.name}>
                <span>{proposal.label}</span>{" "}
                <span className="muted">{proposal.fieldType}</span>{" "}
                <button
                  type="button"
                  onClick={() => void accept(proposal)}
                  disabled={busy}
                >
                  Accept
                </button>
              </li>
            ))}
          </ul>
        ) : null}
      </div>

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
        <button
          type="button"
          aria-pressed={prepareFormDraw}
          onClick={() => setPrepareFormDraw(!prepareFormDraw)}
        >
          {prepareFormDraw ? "Drag a box on the page (cancel)" : "Draw region on page"}
        </button>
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
        Create field
      </button>

      {prepareFormPending.length > 0 ? (
        <ul className="prepare-form-pending" aria-label="Fields to save">
          {prepareFormPending.map((field, index) => (
            <li key={`${field.name}-${index}`}>
              <span>{field.name}</span> <span className="muted">{field.fieldType}</span>{" "}
              <button type="button" onClick={() => removePending(index)} disabled={busy}>
                Remove
              </button>
            </li>
          ))}
        </ul>
      ) : null}

      <button
        type="button"
        onClick={() => void saveForm()}
        disabled={busy || prepareFormPending.length === 0}
      >
        {busy ? "Saving…" : "Save form"}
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
