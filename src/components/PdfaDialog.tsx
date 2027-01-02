/**
 * P3.16.1 — the PDF/A and standards check dialog (design D3/D4/D5/D6).
 *
 * Reached from the File group of the Menu, and shaped like the Compress dialog rather than a
 * left-column panel. Its three actions are the three the design freezes: save a minimal
 * PDF/A-2b conformance copy, run DocuPro's own rule list on demand, and export the
 * self-contained HTML report. The limits sentence is copy, not decoration: the check is
 * DocuPro's own and is not a certification.
 */

import { useState } from "react";
import { checkPdfa, exportPdfaReport, savePdfaCopy, toAppError } from "../api/invoke";
import type { PdfaCheck, PdfaOutcome } from "../api/types";
import { IconX } from "./icons";

const LIMITS_SENTENCE =
  "These are DocuPro's own checks, not veraPDF and not a certification.";

export function PdfaDialog({
  documentId,
  onClose,
}: {
  documentId: string;
  onClose: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [check, setCheck] = useState<PdfaCheck | null>(null);
  const [outcome, setOutcome] = useState<PdfaOutcome | null>(null);
  const [reportPath, setReportPath] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);

  const run = async (action: "check" | "save" | "report") => {
    setBusy(true);
    setFailure(null);
    try {
      if (action === "check") {
        setCheck(await checkPdfa(documentId));
      } else if (action === "save") {
        const result = await savePdfaCopy(documentId);
        setOutcome(result);
        setCheck(result.check);
      } else {
        const result = await exportPdfaReport(documentId);
        setReportPath(result.path);
      }
    } catch (cause: unknown) {
      setFailure(toAppError(cause).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="notices-backdrop" role="presentation" onClick={onClose}>
      <section
        className="notices-panel pdfa-panel"
        role="dialog"
        aria-modal="true"
        aria-labelledby="pdfa-title"
        onClick={(event) => event.stopPropagation()}
      >
        <header className="notices-header">
          <h2 id="pdfa-title">PDF/A and standards check</h2>
          <button
            type="button"
            onClick={onClose}
            disabled={busy}
            aria-label="Close PDF/A and standards check"
          >
            <IconX size={14} />
          </button>
        </header>

        <div className="notices-body">
          <p>{LIMITS_SENTENCE}</p>

          <div className="compress-actions">
            <button
              type="button"
              onClick={() => void run("save")}
              disabled={busy}
            >
              Save as PDF/A-2b copy
            </button>
            <button
              type="button"
              onClick={() => void run("check")}
              disabled={busy}
            >
              Check current document
            </button>
            <button
              type="button"
              onClick={() => void run("report")}
              disabled={busy}
            >
              Export report
            </button>
          </div>

          {failure ? (
            <div className="compress-failure" role="alert">
              <p>{failure}</p>
            </div>
          ) : null}

          {outcome ? (
            <div className="pdfa-outcome" role="status" data-testid="pdfa-save-outcome">
              <p>Written to {outcome.path}</p>
              <p>A {outcome.standard} copy was written.</p>
              {outcome.dropped.length > 0 ? (
                <p>Dropped for PDF/A-2b: {outcome.dropped.join(", ")}.</p>
              ) : (
                <p>Nothing had to be dropped for PDF/A-2b.</p>
              )}
            </div>
          ) : null}

          {check ? (
            <>
              <h3>Findings</h3>
              <div data-testid="pdfa-findings">
                {check.findings.length === 0 ? (
                  <p>No findings from DocuPro&apos;s checks.</p>
                ) : (
                  <ul>
                    {check.findings.map((finding) => (
                      <li key={`${finding.code}:${finding.object}:${finding.message}`}>
                        <strong>{finding.code}</strong> — {finding.object}: {finding.message}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
              <h3>Not checked</h3>
              <div data-testid="pdfa-not-checked">
                <ul>
                  {check.notChecked.map((item) => (
                    <li key={item.code}>
                      <strong>{item.code}</strong> Not checked: {item.message}
                    </li>
                  ))}
                </ul>
              </div>
            </>
          ) : null}

          {reportPath ? (
            <div className="pdfa-report" role="status" data-testid="pdfa-report-outcome">
              <p>Report written to {reportPath}</p>
            </div>
          ) : null}
        </div>
      </section>
    </div>
  );
}
