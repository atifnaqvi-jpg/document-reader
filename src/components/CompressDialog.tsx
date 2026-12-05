/**
 * P3.4: the compress surface, and the three things it must say out loud.
 *
 * The design (`docs/P3.4-ORGANIZE-COMPRESS-DESIGN.md` §5.1, §8) fixes the copy as part of the
 * contract, because each sentence below exists to prevent a specific false belief:
 *
 * 1. **The lossy option is off by default and is irreversible.** §8.2 measured that the visible size
 *    win comes from a Flate->JPEG transcode at *unchanged* pixel dimensions, while linearization and
 *    object-stream cleanup — most of the "opens faster" — are lossless and usually invisible. A
 *    surface that said only "makes your file smaller" would pass every size test while telling the
 *    user nothing true about what was lost. Ruled Q2 also bans the resolution-reduction vocabulary
 *    from this surface: qpdf has no resampling option at all (R10), so using it would be a fiction
 *    about a capability. `tests/compress_acceptance.rs` row 12 fails the build if it comes back,
 *    which is why this comment names the ban rather than quoting it.
 *
 * 2. **A signature refusal is explained, not merely enforced.** R9 makes an `Intact` signature a
 *    refusal; §8.1 is the reason it is also a *product* decision. The refusal sentence arrives from
 *    Rust already built (`intact_refusal`), so the words that name the signer and both honest
 *    choices exist in one place and cannot drift between the two languages.
 *
 * 3. **An already-damaged signature is disclosed.** Ruled Q1: that case compresses, and the result
 *    carries `preExistingDamageNotice`. Dropping it would render "Compressed" over a document whose
 *    signature is broken, which is exactly the silence D-O10 exists to prevent.
 *
 * The numbers reported are always measured from the written file, never inferred from the checkbox:
 * `imageTreatment` comes back from the backend for the same reason.
 */

import { useCallback, useEffect, useState } from "react";
import { compressAvailability, compressDocument, toAppError } from "../api/invoke";
import type { CompressedResult } from "../api/invoke";

/** `12,345` -> a short human size. Exact bytes stay available in the title attribute. */
function humanSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const kib = bytes / 1024;
  if (kib < 1024) return `${kib.toFixed(1)} KB`;
  return `${(kib / 1024).toFixed(1)} MB`;
}

function percentSaved(before: number, after: number): string {
  if (before <= 0) return "0 %";
  const saved = ((before - after) / before) * 100;
  return `${saved.toFixed(0)} %`;
}

export interface CompressDialogProps {
  documentId: string;
  /** Called with the path of the compressed copy, so the library can offer to open it. */
  onCompressed?: (result: CompressedResult) => void;
  onClose?: () => void;
}

export function CompressDialog({ documentId, onCompressed, onClose }: CompressDialogProps) {
  // Off, per ruling Q2. The default is stated here rather than inherited, because a default that
  // silently re-encodes the user's images is the one thing a compress must not do quietly.
  const [optimizeImages, setOptimizeImages] = useState(false);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<CompressedResult | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);

  const run = useCallback(async () => {
    setBusy(true);
    setRefusal(null);
    setFailure(null);
    setResult(null);
    try {
      const outcome = await compressDocument(documentId, optimizeImages);
      setResult(outcome);
      onCompressed?.(outcome);
    } catch (error) {
      const appError = toAppError(error);
      // The two outcomes call for different UI: a signature refusal is a decision the user can act
      // on, and a failure is a defect or a bad file. Collapsing them would put "compression failed"
      // over a document that was never going to be compressed.
      if (appError.code === "COMPRESS_REFUSED_SIGNATURE") {
        setRefusal(appError.message);
      } else {
        setFailure(appError.message);
      }
    } finally {
      setBusy(false);
    }
  }, [documentId, optimizeImages, onCompressed]);

  return (
    <section className="compress-dialog" aria-label="Compress document">
      <h2>Compress</h2>
      <p>
        Rewrites the file&apos;s internal structure so it opens faster and is smaller.
      </p>

      <label className="compress-option">
        <input
          type="checkbox"
          checked={optimizeImages}
          onChange={(event) => setOptimizeImages(event.target.checked)}
          disabled={busy}
        />
        <span>
          <strong>Lossy image compression (JPEG)</strong> — off by default.
        </span>
      </label>
      <p className="compress-option-detail">
        Turning this on re-encodes page images as JPEG at their <em>existing pixel dimensions</em>;
        resolution is not reduced. This is where the large savings come from on a scanned document,
        and it is irreversible. Linearization and object-stream cleanup are always applied and are
        lossless — they are most of the &quot;opens faster&quot;, and often little of the size.
      </p>

      <div className="compress-actions">
        <button type="button" onClick={run} disabled={busy}>
          {busy ? "Compressing…" : "Compress"}
        </button>
        {onClose ? (
          <button type="button" onClick={onClose} disabled={busy}>
            Cancel
          </button>
        ) : null}
      </div>

      {refusal ? (
        <div className="compress-refusal" role="alert">
          {/* The sentence is built in Rust so the signer's name and both honest choices exist in
              exactly one place. Rendering the raw message is the point, not laziness. */}
          <p>{refusal}</p>
        </div>
      ) : null}

      {failure ? (
        <div className="compress-failure" role="alert">
          <p>{failure}</p>
        </div>
      ) : null}

      {result ? (
        <div className="compress-result" role="status">
          <p>
            Compressed: {humanSize(result.before)} → {humanSize(result.after)} (
            {percentSaved(result.before, result.after)} smaller).{" "}
            {/* Measured from the output file, never from the checkbox: the label comes back from the
                backend precisely so a disabled control cannot make this sentence lie. */}
            <span data-testid="compress-image-treatment">{result.imageTreatment}</span>.
          </p>
          <p className="compress-output" title={result.path}>
            Written to {result.path}
          </p>
          {result.preExistingDamageNotice ? (
            <div className="compress-damage-notice" role="status">
              {/* D-O10. Rendering "Compressed" without this would drop the one fact that says the
                  app did not break the signature. */}
              <p>{result.preExistingDamageNotice}</p>
            </div>
          ) : null}
          {result.repairNote ? (
            <div className="compress-repair-note" role="status">
              <p>The compress engine repaired a defect to produce this file:</p>
              <pre>{result.repairNote}</pre>
            </div>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}

/**
 * The trigger, and the mount point that was missing (D18).
 *
 * `compress_document` was registered, wired, and covered by acceptance rows while **nothing mounted
 * this dialog**. The shipped 1.5.0 had no compress control anywhere: every panel was shown, and the
 * feature existed only as source. `tests/command_callers.rs` could not catch it because it asks
 * whether `src/api/invoke.ts` names the command, and it does -- the missing link was one level up,
 * between a component and that exported function.
 *
 * The control is **rendered disabled with the backend's own reason** when the sidecar is missing,
 * never hidden. Two failures are being avoided at once: a button that is not there (what 1.5.0
 * shipped) and a button that is there, does nothing, and says nothing (what a naive guard would
 * leave behind). The reason comes from `compress_availability`, which resolves the sidecar through
 * the same function the compress itself uses, so the two cannot disagree.
 */
export function CompressAction({ documentId }: { documentId: string }) {
  const [open, setOpen] = useState(false);
  const [unavailable, setUnavailable] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    compressAvailability().then(
      () => live && setUnavailable(null),
      (error: unknown) => {
        // The backend reports the reason as a plain string; `toAppError` is for commands that
        // return structured failures, and using it here would wrap the sentence in a code.
        if (live) setUnavailable(typeof error === "string" ? error : String(error));
      },
    );
    return () => {
      live = false;
    };
  }, []);

  return (
    <span className="compress-action">
      <button
        type="button"
        disabled={unavailable !== null}
        title={unavailable ?? "Rewrite the file so it opens faster and is smaller"}
        aria-describedby={unavailable !== null ? "compress-unavailable-reason" : undefined}
        onClick={() => setOpen(true)}
      >
        Compress…
      </button>
      {unavailable !== null ? (
        <span className="muted" id="compress-unavailable-reason" role="note">
          {unavailable}
        </span>
      ) : null}
      {open ? (
        <CompressDialog
          documentId={documentId}
          // Closing clears the dialog's own state with it: the component is unmounted below, so a
          // cancelled result cannot reappear on the next open.
          onClose={() => setOpen(false)}
        />
      ) : null}
    </span>
  );
}
