import { useCallback, useState } from "react";
import { indexDocument, toAppError } from "../api/invoke";

/**
 * The "Scan and recognise text" surface (P3.6 S4.2).
 *
 * The All-tools catalogue names this feature as a `panel` (design §9.1's "Scan & OCR" tool card),
 * so a card that promised a panel and led nowhere was unreachable — the P3.4 defect class the
 * reachability guard exists to catch. Before this panel the only caller of `index_document` was
 * the failure banner's **Retry** button, so recognition was reachable only through an error path.
 *
 * ## Automatic first, manual second (P3.5 Q5)
 *
 * Recognition runs **automatically** as part of the index run at import, so this panel is not the
 * only way text gets recognised and must not read as though it were. It explains the automatic
 * path, and the button exists for the two cases automatic indexing cannot cover: a language pack
 * that was missing the first time, and a run that failed. Recognition is additive, never a
 * replacement for the import-time pass.
 *
 * ## Why it does not print an outcome sentence
 *
 * The `IndexingIndicator`, mounted in the same document view, already speaks what recognition did
 * using the one tested `outcomeLine` helper. A second copy here would be the drift hazard that
 * helper's own doc warns against — the copy a user reads would be the one nothing tests. So this
 * panel reports only what belongs to the action it started: it is busy, or it failed.
 */
export function OcrPanel({ documentId }: { documentId: string | null }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const recognise = useCallback(async () => {
    if (!documentId) return;
    setBusy(true);
    setError(null);
    try {
      await indexDocument(documentId);
    } catch (e) {
      // A refused run is reported here rather than thrown: the user asked for it, so they get the
      // answer where they asked, reusing the backend's own sentence.
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  }, [documentId]);

  return (
    <section className="ocr-panel" aria-label="Scan and recognise text">
      <h3>Scan and recognise text</h3>
      <p className="muted">
        Text on scanned pages is recognised automatically when a document opens, so search can
        find it. Recognise again only if a language pack was missing or a run failed.
      </p>
      <button type="button" onClick={() => void recognise()} disabled={!documentId || busy}>
        {busy ? "Recognising…" : "Recognise text now"}
      </button>
      {error ? <p className="ocr-error muted">{error}</p> : null}
    </section>
  );
}
