import { AllToolsSurface } from "./AllToolsSurface";
import { IconX } from "./icons";
import type { CatalogueEntry } from "./toolCatalogue";

/**
 * The `All tools` panel (P3.6 S1.2, catalogue S4.1).
 *
 * The ruling (design Q2a) is that the `All tools` tab is a navigation surface and this panel is a
 * **separate object with its own lifetime**. The tab opens it; closing the tab must not close it.
 * So the panel has its own close control and its own state in `App`, and neither is derived from
 * the other.
 *
 * Its contents are the catalogue (`AllToolsSurface`). A card chosen here is a place to go, so the
 * panel reports the choice upward: the caller reveals the document the tool acts on and closes
 * this browser, which is a different gesture from closing it by hand.
 */
export function AllToolsPanel({
  onClose,
  hasDocument,
  onChoose,
}: {
  onClose: () => void;
  hasDocument: boolean;
  onChoose?: (entry: CatalogueEntry) => void;
}) {
  return (
    <aside className="tools-panel" role="complementary" aria-label="All tools panel">
      <button
        type="button"
        className="tools-panel-close"
        aria-label="Close All tools panel"
        onClick={onClose}
      >
        <IconX size={14} />
      </button>
      <AllToolsSurface hasDocument={hasDocument} onChoose={onChoose} />
    </aside>
  );
}
