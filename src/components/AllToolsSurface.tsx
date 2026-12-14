import { useMemo, useState } from "react";
import { CATALOGUE, filterCatalogue } from "./toolCatalogue";
import type { CatalogueEntry } from "./toolCatalogue";

/**
 * The `All tools` catalogue (P3.6 S4.1, design §3).
 *
 * A flat grid of every shipped feature, a search field above it, and no gating badge: nothing is
 * withheld in DocuPro, so a lock or an upsell marker would invent a restriction the product does
 * not have. The copy and the structure both carry that — the grid names only what works.
 *
 * ## What choosing a card does
 *
 * A card is a *place to go*, not a settings form (those configure a tool the rail already put in
 * force). Choosing one closes the browser and leaves the user on the document whose tools the card
 * names, which is where every document-scoped tool lives. A card that needs a document is disabled
 * with a stated reason when none is open, rather than opening a surface with nothing to act on.
 */
export function AllToolsSurface({
  hasDocument,
  onChoose,
}: {
  /** Whether a document is open, which decides whether a document-scoped card can be used. */
  hasDocument: boolean;
  /** Called when a usable card is chosen, so the caller can reveal the document. */
  onChoose?: (entry: CatalogueEntry) => void;
}) {
  const [query, setQuery] = useState("");
  const visible = useMemo(() => filterCatalogue(CATALOGUE, query), [query]);

  return (
    <section className="all-tools-surface" aria-label="All tools">
      <h1>All tools</h1>
      {/* Above the grid, so the field filters what is below it rather than what is above. */}
      <label className="all-tools-search">
        <span className="visually-hidden">Search tools</span>
        <input
          type="search"
          value={query}
          placeholder="Search tools…"
          onChange={(event) => setQuery(event.target.value)}
        />
      </label>

      {visible.length === 0 ? (
        <p className="all-tools-empty muted">No tools match your search.</p>
      ) : (
        // One flat list of cards. Every entry is a direct child with no intervening group, which is
        // what makes it a catalogue rather than the panel stack this shell replaces.
        <ul className="all-tools-grid" aria-label="Tool catalogue">
          {visible.map((entry) => {
            const unavailable = entry.needsDocument && !hasDocument;
            return (
              <li key={entry.id} className="all-tools-card">
                <button
                  type="button"
                  disabled={unavailable}
                  title={unavailable ? "Open a document to use this tool" : entry.hint}
                  onClick={() => {
                    if (unavailable) return;
                    onChoose?.(entry);
                  }}
                >
                  {entry.label}
                </button>
                <span className="all-tools-hint muted">{entry.hint}</span>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
