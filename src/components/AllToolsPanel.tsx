import { AllToolsSurface } from "./AllToolsSurface";

/**
 * The `All tools` panel (P3.6 S1.2).
 *
 * The ruling (design Q2a) is that the `All tools` tab is a navigation surface and this panel is a
 * **separate object with its own lifetime**. The tab opens it; closing the tab must not close it.
 * So the panel has its own close control and its own state in `App`, and neither is derived from
 * the other. Its catalogue is S4.1; until then it reuses the honest empty `AllToolsSurface`.
 */
export function AllToolsPanel({ onClose }: { onClose: () => void }) {
  return (
    <aside className="tools-panel" role="complementary" aria-label="All tools panel">
      <button
        type="button"
        className="tools-panel-close"
        aria-label="Close All tools panel"
        onClick={onClose}
      >
        ✕
      </button>
      <AllToolsSurface />
    </aside>
  );
}
