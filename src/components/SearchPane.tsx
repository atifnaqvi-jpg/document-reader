import { useEffect, useRef, useState } from "react";
import {
  getIndexTrace,
  getIndexTracePath,
  search,
  toAppError,
} from "../api/invoke";
import type { AppError, IndexStatus, LibraryEntry, SearchHit } from "../api/types";
import { useIndexStatus } from "../hooks/useIndexStatus";

interface Props {
  /** Used to label hits: the index stores ids, the UI shows titles. */
  entries: LibraryEntry[];
  /**
   * `annotationId` is non-null only for a hit that came from an annotation (D-A12): the
   * caller selects that row so the hit resolves to the mark, not merely to its page.
   */
  onOpenHit: (entry: LibraryEntry, page: number, annotationId: string | null) => void;
  /**
   * The document currently open in the viewer, or null.
   *
   * Why the search pane needs it: a zero-hit search used to show only the static hint, which talks
   * about indexing still being in progress. On 1.6.0 that hint was the *only* thing under the box
   * while the page in front of the user had been recognised, found to contain no separable ink,
   * and filed image-only — so the one sentence that explained the empty result was rendered in a
   * different pane, and the user read "No matches. ... may still be indexing" instead. The reason
   * has to appear where the question was asked.
   */
  docId: string | null;
  /**
   * P3.18.1 D3: bumped by every launcher (Ctrl+F, the View menu, the Find text card) so a
   * mounted pane focuses its search box without stealing focus on an ordinary mount.
   */
  focusNonce?: number;
}

/** Debounce for the search box: typing should not fire a query per keystroke. */
const SEARCH_DEBOUNCE_MS = 200;
const RESULT_LIMIT = 50;

export function SearchPane({ entries, onOpenHit, docId, focusNonce = 0 }: Props) {
  const inputRef = useRef<HTMLInputElement>(null);
  // The launcher's focus request: runs on mount (a closed column that just opened) and on each
  // nonce bump (a second Ctrl+F while the column is already open).
  useEffect(() => {
    if (focusNonce > 0) inputRef.current?.focus();
  }, [focusNonce]);
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [error, setError] = useState<AppError | null>(null);
  const [searching, setSearching] = useState(false);
  // `null` = not asked for. A string is the line (or an explanation of why there is none).
  const [trace, setTrace] = useState<string | null>(null);
  const [tracePath, setTracePath] = useState<string | null>(null);
  const { status: openStatus } = useIndexStatus(docId);
  const openReason = openStatus ? outcomeLine(openStatus) : null;

  // The path is fetched once, not per document: it is a constant of the install.
  useEffect(() => {
    let cancelled = false;
    getIndexTracePath()
      .then((path) => {
        if (!cancelled) setTracePath(path);
      })
      .catch(() => {
        // A missing path only means the line below shows "…" instead of a location.
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    const trimmed = query.trim();
    if (trimmed === "") {
      setHits([]);
      setError(null);
      return;
    }

    let cancelled = false;
    setSearching(true);
    const timer = window.setTimeout(() => {
      search(trimmed, RESULT_LIMIT)
        .then((results) => {
          if (!cancelled) setHits(results);
        })
        .catch((e) => {
          if (!cancelled) setError(toAppError(e));
        })
        .finally(() => {
          if (!cancelled) setSearching(false);
        });
    }, SEARCH_DEBOUNCE_MS);

    // Cancelling the timer on every keystroke is what makes this a debounce rather than
    // a request per character.
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [query]);

  const titleFor = (documentId: string) => {
    const entry = entries.find((candidate) => candidate.id === documentId);
    return entry?.title ?? "(untitled)";
  };

  return (
    <div className="search-pane">
      <label className="search-box">
        <span className="visually-hidden">Search documents</span>
        <input
          ref={inputRef}
          type="search"
          value={query}
          placeholder="Search text…"
          onChange={(event) => setQuery(event.target.value)}
        />
      </label>

      {error ? (
        <p className="muted" role="alert">
          {error.message}
        </p>
      ) : null}

      {query.trim() !== "" && !searching && hits.length === 0 && !error ? (
        openReason ? (
          <>
            {/* The document's own reason, first, because it is an answer and the hint is not:
                "1 page had no text to recognise" explains the empty list, while "may still be
                indexing" invites the user to wait for something that already finished. */}
            <p className="muted" role="status">
              No matches. {openReason}
            </p>
            <p className="muted">
              Text is indexed when a document is opened, so a document added before now may
              still be indexing.
            </p>
          </>
        ) : (
          <p className="muted">
            No matches. Text is indexed when a document is opened, so a document added
            before now may still be indexing.
          </p>
        )
      ) : null}

      {/* The trace for the open document, on demand. It answers the question the pane has
          already asked: which path did indexing take for *this* file. Shown only when asked,
          because a line of key=value is noise until something is wrong. */}
      {docId ? (
        <div className="index-trace">
          <button
            type="button"
            className="link-button"
            onClick={() => {
              if (trace !== null) {
                setTrace(null);
                return;
              }
              getIndexTrace(docId)
                .then((report) =>
                  setTrace(
                    report.kind === "line"
                      ? report.line
                      : report.kind === "failed"
                        ? report.error
                        : "no trace yet for this document",
                  ),
                )
                .catch((e) => setTrace(toAppError(e).message));
            }}
          >
            {trace === null ? "Show indexing trace" : "Hide indexing trace"}
          </button>
          {trace !== null ? (
            <>
              <p className="muted" role="status" data-testid="index-trace-line">
                {trace}
              </p>
              {/* Naming the file turns "send us a log" into a path they can find. */}
              <p className="muted">
                Full log: <code>{tracePath ?? "…"}</code>
              </p>
            </>
          ) : null}
        </div>
      ) : null}

      {hits.length > 0 ? (
        <ul className="search-results">
          {hits.map((hit, index) => (
            <li key={`${hit.documentId}:${hit.page}:${index}`}>
              <button
                type="button"
                onClick={() => {
                  const entry = entries.find((c) => c.id === hit.documentId);
                  if (entry) onOpenHit(entry, hit.page, hit.annotationId);
                }}
              >
                <span className="search-title">{titleFor(hit.documentId)}</span>
                <span className="search-page">p. {hit.page + 1}</span>
                {/* A hit from a note the user wrote is labelled (P2-D5): without it,
                    "my own comment" and "the book's text" look identical in the list. */}
                {hit.origin === "annotation" ? (
                  <span className="search-origin" title="From your annotation">
                    note
                  </span>
                ) : null}
                {/* The snippet is FTS5's own output: matches are wrapped in [ ] by the
                    backend's snippet() call, so it is rendered as text, never as HTML. */}
                <span className="search-snippet">{hit.snippet}</span>
              </button>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}

/** Progress and failure state for the selected document's index (P1-D6). */
export function IndexingIndicator({ docId }: { docId: string | null }) {
  const { status, error, retrying, retry } = useIndexStatus(docId);

  if (!docId || (!status && !error)) return null;

  if (error) {
    return (
      <div className="index-status failed" role="alert">
        <span>Indexing failed.</span>
        <button type="button" onClick={retry} disabled={retrying}>
          {retrying ? "Retrying…" : "Retry"}
        </button>
      </div>
    );
  }

  if (status?.state === "failed") {
    return (
      <div className="index-status failed" role="alert">
        <span>Indexing failed; search will miss this document.</span>
        <button type="button" onClick={retry} disabled={retrying}>
          {retrying ? "Retrying…" : "Retry"}
        </button>
      </div>
    );
  }

  if (status?.state === "done") {
    // P3.5 (ruled Q3/Q4): one line per document saying what recognition actually did, and saying
    // nothing when there is nothing to say. A born-digital document produces no message, because a
    // notice on every document is noise the user learns to ignore — which would then hide the one
    // case that matters.
    const text = outcomeLine(status);
    if (text === null) return null;
    return (
      <div className="index-status notice" role="status">
        <span>{text}</span>
      </div>
    );
  }

  if (status?.state !== "running") return null;

  // `total` is 0 until the page count is known, so an indeterminate label is shown
  // rather than a nonsensical "0 / 0".
  const label =
    status.total > 0
      ? `Indexing ${status.done} / ${status.total}`
      : "Indexing…";

  return (
    <div className="index-status running" role="status">
      <span>{label}</span>
      {status.total > 0 ? (
        <progress value={status.done} max={status.total} />
      ) : null}
    </div>
  );
}

/**
 * The outcome line for a stored status, or null when there is nothing worth saying.
 *
 * Extracted from `IndexingIndicator` so the search pane can render the *same* sentence next to the
 * box that produced the empty result. Two copies of this logic would drift, and the pane a user
 * reads is exactly where drift is invisible: the copy on screen would be the one nothing tested.
 */
export function outcomeLine(status: IndexStatus): string | null {
  if (status.languageUnavailable) {
    return "This document's language is not bundled, so its pages were not recognised. This build recognises English only.";
  }
  return describeIndexOutcome(
    status.pagesRecognized ?? 0,
    status.pagesImageOnly ?? 0,
    status.pagesSkipped ?? 0,
    status.total,
    status.imageOnlyReason ?? null,
    status.pagesText ?? null,
    status.skippedReason ?? null,
  );
}

/**
 * The one-line summary of what recognition did to a document (P3.5 D-C7, ruled Q4).
 *
 * Counts are named per document rather than as 500 per-page banners, and the three outcomes are
 * kept distinct because they mean different things to the user: pages read, pages with nothing to
 * read, and pages that failed.
 */
export function describeIndexOutcome(
  recognised: number,
  imageOnly: number,
  failed: number,
  total = 0,
  reason: string | null = null,
  pagesText: number | null = null,
  skippedReason: string | null = null,
): string | null {
  const pages = (n: number) => (n === 1 ? "1 page" : `${n} pages`);

  // Every recognition counter zero has two meanings and they must not be conflated:
  //
  // * the whole document came from a text layer — nothing to say, and saying it on every document
  //   trains the user to ignore the line (ruled Q4); and
  // * nothing was counted at all — which is the shape that produced D20's silence and must always
  //   speak.
  //
  // `pagesText` is what makes them distinguishable. A record written before that field existed is
  // `null`, and the conservative reading is taken: if the document has pages and nothing explains
  // them, say so. Under-reporting is how the defect shipped; over-reporting is a line the user can
  // see and we can fix.
  if (recognised === 0 && imageOnly === 0 && failed === 0) {
    const explainedByTextLayer = pagesText !== null && pagesText > 0;
    // A stored reason always speaks, whatever `pagesText` says. A failure record that explains
    // itself must not be suppressed by a counter left over from an earlier successful run: the
    // question the user is asking ("why is my search empty?") has an answer on hand, and hiding it
    // is the silence this whole branch exists to prevent.
    if ((explainedByTextLayer || total === 0) && !skippedReason) return null;
  }

  const parts: string[] = [];
  if (recognised > 0) {
    parts.push(`Text recognised on ${pages(recognised)}`);
  }
  if (imageOnly > 0) {
    parts.push(
      `${pages(imageOnly)} had no text to recognise; search will not find text on ${
        imageOnly === 1 ? "it" : "them"
      }`,
    );
  }
  if (failed > 0) {
    // The reason is attached to the count it explains: "1 page could not be read" without a cause
    // is the sentence that let D20 ship, because "could not be read" sounds like bad paper rather
    // than a defect the user could report.
    parts.push(
      skippedReason
        ? `${pages(failed)} could not be read (${skippedReason})`
        : `${pages(failed)} could not be read`,
    );
  }

  // Every page attempted, nothing to show for any of them. Before this branch the three counts
  // could all be zero *with pages present* and the sentence degraded to a bare ".", or to nothing
  // at all, which is what the pane did on 1.6.0. A user must never be left without a line.
  //
  // `skippedReason` is printed here, not only beside a failure count. A run that could not start —
  // a missing engine, a load failure before the engine's `main` ran — records zero skipped pages,
  // because no page was ever attempted. Attaching the reason only to `failed > 0` therefore dropped
  // the one sentence that says "this is an installation problem, not your document", and left the
  // fallback below to blame the paper. Measured 2026-12-11: a stored reason reading "the bundled
  // text-recognition engine is missing from C:/…" rendered as "the pages may be images without a
  // text layer".
  if (parts.length === 0) {
    parts.push(
      skippedReason
        ? `Indexing could not run (${skippedReason})`
        : `No searchable text was found on ${pages(total)}; the pages may be images without a text layer`,
    );
  }

  // The engine's own reason, when it had one: "read 12 words below the floor" is actionable where
  // "nothing to recognise" is not.
  if (reason) {
    parts.push(reason);
  }

  return `${parts.join(". ")}.`;
}
