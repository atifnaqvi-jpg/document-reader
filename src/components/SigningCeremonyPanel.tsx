/**
 * P3.9.2: the signing ceremony panel.
 *
 * The ceremony — choosing an identity and the disclosure fields, then sealing — is repeated
 * configuration, so it lives in the tool panel beside the page (Q5, and the 2026-12-16 ruling).
 * The one irreversible decision stays in `SignDialog`: this panel leads into it, shows the current
 * state, and records a rejection without touching the document.
 *
 * State is persisted by the backend (`signing_ceremony`, `begin_signing_ceremony`,
 * `reject_signing_ceremony`), not owned by this component or by the dialog. Closing the panel or the
 * app therefore resumes mid-ceremony, and a rejected ceremony remains a state rather than a lost
 * file (Q2a).
 */

import { type FormEvent, useCallback, useEffect, useId, useRef, useState } from "react";
import { save as saveFileDialog } from "@tauri-apps/plugin-dialog";
import {
  addSignatureField,
  beginSigningCeremony,
  getSigningCeremony,
  listSignatureFields,
  rejectSigningCeremony,
  saveVerificationReport,
  toAppError,
} from "../api/invoke";
import type { CeremonyDraft, SignatureField, SigningCeremony } from "../api/types";
import { SignDialog } from "./SignDialog";

/** Human wording for each persisted state; `data-state` carries the wire value. */
export const CEREMONY_LABELS: Record<SigningCeremony["state"], string> = {
  unsigned: "unsigned",
  "partially-signed": "partially signed",
  sealed: "sealed",
  rejected: "rejected",
};

/** Human wording for each signature-field state; `data-state` carries the wire value. */
export const SIGNATURE_FIELD_LABELS: Record<SignatureField["state"], string> = {
  unsigned: "unsigned",
  signed: "signed",
};

/** The draft fields a persisted ceremony resumes. */
export function draftFromCeremony(ceremony: SigningCeremony): CeremonyDraft {
  return {
    pfxPath: ceremony.pfxPath,
    storeCertificateDerHex: ceremony.storeCertificateDerHex,
    certificationLevel: ceremony.certificationLevel,
    reason: ceremony.reason,
    location: ceremony.location,
  };
}

export function SigningCeremonyPanel({
  documentId,
  signedTick = 0,
  onSigned,
}: {
  documentId: string;
  /** Bumped by the shell after a signature is written so this panel re-reads the state. */
  signedTick?: number;
  /** Called after the file changes, so the badge re-reads it. */
  onSigned?: () => void;
}) {
  const [ceremony, setCeremony] = useState<SigningCeremony | null>(null);
  const [draft, setDraft] = useState<CeremonyDraft>({});
  const [fields, setFields] = useState<SignatureField[] | null>(null);
  const [fieldOwner, setFieldOwner] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [reportPath, setReportPath] = useState<string | null>(null);
  const [dialogOpen, setDialogOpen] = useState(false);
  const draftRef = useRef<CeremonyDraft>({});
  const timerRef = useRef<number | null>(null);
  const fieldsHeadingId = useId();
  const fieldOwnerId = useId();

  const refresh = useCallback(() => {
    return Promise.all([getSigningCeremony(documentId), listSignatureFields(documentId)])
      .then(([value, listed]) => {
        setCeremony(value);
        const resumed = draftFromCeremony(value);
        draftRef.current = resumed;
        setDraft(resumed);
        setFields(listed);
      })
      .catch((failure: unknown) => {
        setError(toAppError(failure).message);
      });
  }, [documentId]);

  useEffect(() => {
    let live = true;
    Promise.resolve()
      .then(() => getSigningCeremony(documentId))
      .then((value) => {
        if (!live) return;
        setCeremony(value);
        const resumed = draftFromCeremony(value);
        draftRef.current = resumed;
        setDraft(resumed);
      })
      .catch((failure: unknown) => {
        if (live) setError(toAppError(failure).message);
      });
    return () => {
      live = false;
    };
  }, [documentId, signedTick]);

  useEffect(() => {
    let live = true;
    Promise.resolve()
      .then(() => listSignatureFields(documentId))
      .then((listed) => {
        if (live) setFields(listed);
      })
      .catch((failure: unknown) => {
        if (live) setError(toAppError(failure).message);
      });
    return () => {
      live = false;
    };
  }, [documentId, signedTick]);

  useEffect(
    () => () => {
      if (timerRef.current !== null) window.clearTimeout(timerRef.current);
    },
    [],
  );

  const persistNow = useCallback(
    (next: CeremonyDraft) => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
      }
      return beginSigningCeremony(documentId, next)
        .then((updated) => {
          setCeremony(updated);
          return updated;
        })
        .catch((failure: unknown) => {
          setError(toAppError(failure).message);
          return null;
        });
    },
    [documentId],
  );

  const handleDraftChange = useCallback(
    (next: CeremonyDraft) => {
      draftRef.current = next;
      setDraft(next);
      if (timerRef.current !== null) window.clearTimeout(timerRef.current);
      timerRef.current = window.setTimeout(() => {
        timerRef.current = null;
        void persistNow(next);
      }, 50);
    },
    [persistNow],
  );

  const openConfirm = () => {
    setError(null);
    setDialogOpen(true);
    void persistNow(draftRef.current);
  };

  const reject = async () => {
    setError(null);
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    try {
      const updated = await rejectSigningCeremony(documentId);
      setCeremony(updated);
      setDialogOpen(false);
    } catch (failure: unknown) {
      setError(toAppError(failure).message);
    }
  };

  const saveReport = async () => {
    setError(null);
    setReportPath(null);
    try {
      const target = await saveFileDialog({
        defaultPath: "verification-report.pdf",
        filters: [{ name: "PDF", extensions: ["pdf"] }],
      });
      if (typeof target !== "string") return;
      await saveVerificationReport(documentId, target);
      setReportPath(target);
    } catch (failure: unknown) {
      setError(toAppError(failure).message);
    }
  };

  const submitField = async (event: FormEvent) => {
    event.preventDefault();
    const owner = fieldOwner.trim();
    if (!owner) return;
    setError(null);
    try {
      const added = await addSignatureField(documentId, owner);
      setFields((current) => [...(current ?? []), added]);
      setFieldOwner("");
    } catch (failure: unknown) {
      setError(toAppError(failure).message);
    }
  };

  const state = ceremony?.state ?? "unsigned";
  const hasIdentity =
    draft.storeCertificateDerHex != null || draft.pfxPath != null;
  const identitySummary =
    draft.storeCertificateDerHex != null
      ? "Windows certificate store"
      : draft.pfxPath ?? "not chosen";
  const levelSummary =
    draft.certificationLevel != null
      ? `Certification P=${draft.certificationLevel}`
      : "Approval signature";

  return (
    <section
      className="ceremony-panel"
      role="region"
      aria-label="Signing ceremony"
      data-state={state}
    >
      <h3>Signing ceremony</h3>
      <p className="ceremony-panel__state">
        Ceremony state:{" "}
        <strong data-state={state}>{CEREMONY_LABELS[state]}</strong>
      </p>

      {ceremony === null && error === null ? (
        <p role="status">Reading ceremony…</p>
      ) : null}

      <dl className="ceremony-panel__draft">
        <dt>Identity</dt>
        <dd>{identitySummary}</dd>
        <dt>Type of signature</dt>
        <dd>{levelSummary}</dd>
        {draft.reason ? (
          <>
            <dt>Reason</dt>
            <dd>{draft.reason}</dd>
          </>
        ) : null}
        {draft.location ? (
          <>
            <dt>Location</dt>
            <dd>{draft.location}</dd>
          </>
        ) : null}
      </dl>

      {state === "sealed" && ceremony?.signedPath ? (
        <p className="ceremony-panel__sealed" role="status">
          Sealed copy: <span className="path">{ceremony.signedPath}</span>
        </p>
      ) : null}
      {state === "rejected" ? (
        <p className="muted">
          The ceremony was rejected. The document file was not changed, and the rejection is
          recorded as its own state.
        </p>
      ) : null}
      {state === "partially-signed" && ceremony?.lastFailure ? (
        <p className="ceremony-panel__failure" role="status">
          The ceremony stopped partway: {ceremony.lastFailure}. The document was not signed and
          its unsigned signature fields remain unsigned.
        </p>
      ) : null}
      {state === "partially-signed" && !hasIdentity ? (
        <p className="muted">
          In progress. Choose an identity in the confirm-seal step to continue.
        </p>
      ) : null}

      <div className="ceremony-panel__fields" aria-labelledby={fieldsHeadingId}>
        <h4 id={fieldsHeadingId}>Signature fields</h4>
        {fields === null ? (
          <p role="status">Reading signature fields…</p>
        ) : fields.length === 0 ? (
          <p className="muted">No signature fields yet.</p>
        ) : (
          <ul aria-label="Signature fields">
            {fields.map((field) => (
              <li key={field.id} data-state={field.state}>
                <span className="ceremony-panel__field-owner">{field.owner}</span>{" "}
                <span className="ceremony-panel__field-state">
                  {SIGNATURE_FIELD_LABELS[field.state]}
                </span>
              </li>
            ))}
          </ul>
        )}
        <form className="ceremony-panel__field-form" onSubmit={(event) => void submitField(event)}>
          <label htmlFor={fieldOwnerId}>Field owner</label>
          <input
            id={fieldOwnerId}
            value={fieldOwner}
            onChange={(event) => setFieldOwner(event.target.value)}
          />
          <button type="submit" disabled={fieldOwner.trim() === ""}>
            Add field
          </button>
        </form>
      </div>

      {error ? (
        <p className="ceremony-panel__error" role="alert">
          {error}
        </p>
      ) : null}

      {reportPath ? (
        <p className="ceremony-panel__report" role="status">
          Verification report saved: <span className="path">{reportPath}</span>
        </p>
      ) : null}

      <div className="ceremony-panel__actions">
        <button type="button" onClick={openConfirm}>
          Sign…
        </button>
        <button type="button" onClick={() => void saveReport()}>
          Save verification report…
        </button>
        {state !== "sealed" && state !== "rejected" ? (
          <button type="button" onClick={() => void reject()}>
            Reject ceremony
          </button>
        ) : null}
      </div>

      {dialogOpen ? (
        <SignDialog
          documentId={documentId}
          initial={draft}
          onDraftChange={handleDraftChange}
          onClose={() => {
            void persistNow(draftRef.current);
            setDialogOpen(false);
          }}
          onSigned={() => {
            if (timerRef.current !== null) {
              window.clearTimeout(timerRef.current);
              timerRef.current = null;
            }
            setDialogOpen(false);
            void refresh();
            onSigned?.();
          }}
          onTrustChanged={() => onSigned?.()}
          onFailed={() => {
            void refresh();
          }}
        />
      ) : null}
    </section>
  );
}
