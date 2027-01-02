/**
 * P3.11.6 — Settings, with the Default PDF row (design
 * `docs/P3.11-reading-comfort-DESIGN.md` D7).
 *
 * Changing an OS file association must never be silent: the row shows the current state, the
 * action opens an explicit confirmation step, and only Confirm calls the backend (which itself
 * refuses `confirmed: false`). On Windows 10+ the registration is per-user under `HKCU` and the
 * user confirms the final default in Windows Settings, which the backend opens.
 */

import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { BrandLockup } from "./BrandLockup";
import {
  defaultPdfStatus,
  registerDefaultPdf,
  removeDefaultPdf,
  toAppError,
} from "../api/invoke";
import type { AppError, DefaultPdfStatus } from "../api/types";
import { IconX } from "./icons";

type Pending = "register" | "remove" | null;

export function SettingsDialog({ onClose }: { onClose: () => void }) {
  const [status, setStatus] = useState<DefaultPdfStatus | null>(null);
  const [pending, setPending] = useState<Pending>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const [version, setVersion] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    Promise.resolve()
      .then(() => getVersion())
      .then((running) => {
        if (live) setVersion(running);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);

  useEffect(() => {
    let live = true;
    // Started inside a resolved promise so a missing IPC boundary rejects into the catch instead
    // of throwing synchronously out of the effect (the Notices surface uses the same pattern).
    Promise.resolve()
      .then(() => defaultPdfStatus())
      .then((next) => {
        if (live) setStatus(next);
      })
      .catch((cause: unknown) => {
        if (live) setError(toAppError(cause));
      });
    return () => {
      live = false;
    };
  }, []);

  const run = async (action: Pending) => {
    if (!action) return;
    setBusy(true);
    setError(null);
    try {
      const next =
        action === "register" ? await registerDefaultPdf() : await removeDefaultPdf();
      setStatus(next);
      setPending(null);
    } catch (cause: unknown) {
      setError(toAppError(cause));
      setPending(null);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="notices-backdrop" role="presentation" onClick={onClose}>
      <section
        className="notices-panel settings-panel"
        role="dialog"
        aria-modal="true"
        aria-labelledby="settings-title"
        onClick={(event) => event.stopPropagation()}
      >
        <header className="notices-header">
          <h2 id="settings-title">Settings</h2>
          <button type="button" onClick={onClose} aria-label="Close settings">
            <IconX size={14} />
          </button>
        </header>

        <div className="notices-body">
          <section
            className="settings-section"
            role="region"
            aria-label="Default PDF"
          >
            <h3>Default PDF</h3>
            <p>
              DocuPro can register itself as a PDF handler for this Windows account. Windows
              asks you to confirm the default in its own Settings page — DocuPro never changes
              it silently.
            </p>

            {status === null && error === null ? (
              <p className="muted">Checking the current PDF handler…</p>
            ) : null}

            {status && !status.supported ? (
              <p>Default PDF registration is available on Windows only.</p>
            ) : null}

            {status && status.supported ? (
              <>
                <p className="settings-status" data-default-pdf-status={defaultPdfState(status)}>
                  {status.isDefault
                    ? "DocuPro is the default PDF app."
                    : status.registered
                      ? "DocuPro is registered as a PDF handler. Finish choosing it in Windows Settings."
                      : "DocuPro is not registered as a PDF handler."}
                </p>

                {pending === null ? (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => setPending(status.registered ? "remove" : "register")}
                  >
                    {status.registered
                      ? "Remove DocuPro from PDF handlers"
                      : "Make DocuPro the default PDF handler"}
                  </button>
                ) : (
                  <div
                    className="settings-confirm"
                    role="group"
                    aria-label="Confirm default PDF change"
                  >
                    <p>
                      {pending === "register"
                        ? "Register DocuPro as a PDF handler for this Windows account and open Windows Settings to confirm? Windows will not be changed silently."
                        : "Remove DocuPro's PDF handler registration for this Windows account?"}
                    </p>
                    <div className="settings-actions">
                      <button type="button" disabled={busy} onClick={() => void run(pending)}>
                        Confirm
                      </button>
                      <button type="button" disabled={busy} onClick={() => setPending(null)}>
                        Cancel
                      </button>
                    </div>
                  </div>
                )}
              </>
            ) : null}

            {error ? (
              <p className="menu-error" role="alert">
                {error.code}: {error.message}
              </p>
            ) : null}
          </section>

          <section className="settings-section settings-about" role="region" aria-label="About">
            <h3>About</h3>
            <BrandLockup />
            {version ? (
              <p className="about-version" data-about-version>
                Version {version}
              </p>
            ) : null}
          </section>
        </div>
      </section>
    </div>
  );
}

function defaultPdfState(status: DefaultPdfStatus): string {
  if (!status.supported) return "unsupported";
  if (status.isDefault) return "default";
  return status.registered ? "registered" : "unregistered";
}
