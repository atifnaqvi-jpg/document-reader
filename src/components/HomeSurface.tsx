import type { LibraryEntry } from "../api/types";
import { IconFileText } from "./icons";

/** How many documents the Home surface lists. "Recent" is a shortlist, not the library. */
const RECENT_LIMIT = 6;

/**
 * The order the Home surface lists documents in: most recently opened first, with a document
 * that has never been opened falling back to when it was added. This mirrors the backend's own
 * `list` ordering (`COALESCE(last_opened_at, added_at) DESC`), so Home and the library cannot
 * disagree about which document is "most recent".
 *
 * Sorted here rather than trusted from the caller: `entries` is the library array, and a future
 * caller that reorders it (a filter, a search) must not silently reorder "Recent".
 */
export function recentDocuments(entries: LibraryEntry[]): LibraryEntry[] {
  const stamp = (entry: LibraryEntry) => entry.lastOpenedAt ?? entry.addedAt;
  return [...entries].sort((a, b) => stamp(b) - stamp(a)).slice(0, RECENT_LIMIT);
}

/**
 * The minimal Home surface (P3.6 S1.4, design Q1).
 *
 * Two things and no others: the most recent documents, and a way into the tool container. The
 * ruling is explicit about what Home is *not* -- no promotion, no cloud, no sign-in -- and the
 * absent halves are asserted by `src/App.home.test.tsx`, not merely intended by omission.
 *
 * An empty library gets the honest empty state rather than an empty list: *"No documents yet.
 * Open a PDF to begin."* The wording is the ruling's, kept verbatim.
 */
export function HomeSurface({
  entries,
  onOpen: handleOpen,
  onOpenDocument,
  onOpenTools,
}: {
  entries: LibraryEntry[];
  onOpen: () => void;
  onOpenDocument: (entry: LibraryEntry) => void;
  onOpenTools: () => void;
}) {
  const recent = recentDocuments(entries);

  return (
    <section className="home-surface" aria-label="Home">
      <h1>Home</h1>
      <div className="home-actions">
        <button type="button" className="home-open" onClick={handleOpen}>
          Open PDF…
        </button>
        <button type="button" className="home-tools" onClick={onOpenTools}>
          All tools
        </button>
      </div>
      {recent.length === 0 ? (
        <div className="home-empty-block">
          <p className="home-empty">No documents yet. Open a PDF to begin.</p>
          <button type="button" className="home-open" onClick={handleOpen}>
            Open PDF…
          </button>
        </div>
      ) : (
        <ul className="home-recent" role="list" aria-label="Recent documents">
          {recent.map((entry) => (
            <li key={entry.id} className="home-recent-item">
              <button
                type="button"
                className="home-recent-row"
                onClick={() => onOpenDocument(entry)}
              >
                <IconFileText size={16} />
                <span className="home-recent-title">{entry.title ?? "(untitled)"}</span>
              </button>
              <span className="home-recent-meta">
                {entry.format.toUpperCase()}
                {entry.pages != null ? ` · ${entry.pages} pages` : ""}
                {entry.missing ? " · file moved or deleted" : ""}
              </span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
