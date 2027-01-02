/**
 * P3.16.2 — the outcome of **Print comment summaries** (design D7).
 *
 * The copy is named in the outcome and is not deleted behind the user's back. The OS print
 * dialog owns the rest.
 */

import type { PrintCommentsOutcome } from "../api/types";
import { IconX } from "./icons";

export function PrintCommentsDialog({
  outcome,
  onClose,
}: {
  outcome: PrintCommentsOutcome;
  onClose: () => void;
}) {
  return (
    <div className="notices-backdrop" role="presentation" onClick={onClose}>
      <section
        className="notices-panel"
        role="dialog"
        aria-modal="true"
        aria-labelledby="print-comments-title"
        onClick={(event) => event.stopPropagation()}
      >
        <header className="notices-header">
          <h2 id="print-comments-title">Print comment summaries</h2>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close print comment summaries"
          >
            <IconX size={14} />
          </button>
        </header>
        <div className="notices-body" data-testid="print-outcome">
          <p>Written to {outcome.path}</p>
          <p>The copy was handed to the system print dialog and is left in place.</p>
          <p>
            {outcome.comments} comment{outcome.comments === 1 ? "" : "s"} on{" "}
            {outcome.summaryPages} summary page
            {outcome.summaryPages === 1 ? "" : "s"}.
          </p>
        </div>
      </section>
    </div>
  );
}
