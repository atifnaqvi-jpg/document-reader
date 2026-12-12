/**
 * The search pane's hit list (P2-D5/D5c, P3.1 D-A12).
 *
 * Unlike the comment pane, this one does not need a provider: the pane is a pure view over
 * `search()` plus a callback, and the callback is exactly what D-A12 is about -- a hit must
 * resolve to *page and annotation*, not just page.
 *
 * The backend is faked at the IPC boundary through the shared helper, so the pane is driven
 * through the real `src/api/invoke.ts`.
 */

import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { describeIndexOutcome, IndexingIndicator, SearchPane } from "./SearchPane";
import type { IndexStatus, LibraryEntry, SearchHit } from "../api/types";
import { installFakeBackend } from "../test/tauri";
import type { FakeBackend } from "../test/tauri";

let open: FakeBackend | null = null;

afterEach(() => {
  open?.teardown();
  open = null;
});

const ENTRY: LibraryEntry = {
  id: "doc-1",
  title: "A book",
  path: "C:/a.pdf",
  format: "pdf",
  addedAt: 0,
  missing: false,
  lastOpenedAt: null,
  pages: 10,
  author: null,
  encrypted: false,
};

function mount(hits: SearchHit[], docId: string | null = null) {
  const backend = installFakeBackend();
  const opened: { page: number; annotationId: string | null }[] = [];
  backend.on("search", () => hits);
  render(
    <SearchPane
      docId={docId}
      entries={[ENTRY]}
      onOpenHit={(entry, page, annotationId) => {
        opened.push({ page, annotationId });
        void entry;
      }}
    />,
  );
  return { backend, opened };
}

/**
 * The recognition outcome line (P3.5 ruled Q3/Q4, D-C7).
 *
 * These are the assertions the ruling actually asked for, and they are the ones a reader would
 * otherwise have to trust: that a *successful* recognition of a page with nothing on it is said out
 * loud, and that a born-digital document says nothing at all.
 *
 * Driven through `getIndexStatus` over the real `api/invoke.ts`, so the shape crossing the IPC
 * boundary is the shape the component reads. A unit test on `describeIndexOutcome` alone would pass
 * while the field names disagreed at the boundary — which is precisely the P3.4 defect shape, where
 * `getIndexStatus` had no consumer and nothing noticed.
 */
describe("IndexingIndicator recognition outcome", () => {
  function mountIndicator(status: Partial<IndexStatus> | Error) {
    const backend = installFakeBackend();
    backend.on("get_index_status", () => {
      if (status instanceof Error) throw status;
      return { state: "done", done: 10, total: 10, ...status };
    });
    render(<IndexingIndicator docId="doc-1" />);
    return backend;
  }

  /**
   * Waits until the component has actually consumed the read-back.
   *
   * Without this, an assertion that *nothing* is shown passes for the wrong reason: it is true at
   * t=0 while `status` is still `null`, so deleting the very branch under test would leave the test
   * green. Measured: that mutant survived until this helper existed.
   */
  async function settle(backend: ReturnType<typeof installFakeBackend>) {
    await waitFor(() => expect(backend.callsTo("get_index_status")).toHaveLength(1));
    await act(async () => {
      await Promise.resolve();
    });
  }

  it("says a page had no text to recognise, rather than showing nothing", async () => {
    // Q3/Q4 and D-C4 together. This is the whole phase: before it, a scanned document indexed
    // "successfully", contributed zero searchable rows, and the user was told nothing. The silence
    // was indistinguishable from a broken search box.
    mountIndicator({ pagesRecognized: 0, pagesImageOnly: 5, pagesSkipped: 0 });
    const notice = await screen.findByRole("status");
    expect(notice).toHaveTextContent(/5 pages had no text to recognise/i);
    expect(notice).toHaveTextContent(/search will not find text on them/i);
  });

  it("reports pages it read and pages that were empty in one line", async () => {
    mountIndicator({ pagesRecognized: 7, pagesImageOnly: 3, pagesSkipped: 0 });
    const notice = await screen.findByRole("status");
    expect(notice).toHaveTextContent(/Text recognised on 7 pages/i);
    expect(notice).toHaveTextContent(/3 pages had no text to recognise/i);
  });

  it("says nothing at all for a document whose text layer was complete", async () => {
    // The other half of Q4, and the easy one to get wrong: a notice on every document trains the
    // user to ignore the notice, which would then hide the case the notice exists for.
    //
    // `pagesText` is what makes this silence *earned*. Before D20 every counter was zero for this
    // document and for a scanned one whose run counted nothing, and the pane was silent for both.
    const backend = mountIndicator({
      pagesText: 10,
      pagesRecognized: 0,
      pagesImageOnly: 0,
      pagesSkipped: 0,
    });
    await settle(backend);
    expect(backend.callsTo("get_index_status")).toHaveLength(1);
    expect(screen.queryByRole("status")).toBeNull();
    expect(screen.queryByText(/recognis|no text|could not be read/i)).toBeNull();
  });

  it("never stays silent when a document had pages but nothing was counted", async () => {
    // D20 itself. Ten pages, every counter zero, no text layer claimed: this is the status a run
    // that failed to account for its pages leaves behind, and on 1.6.0 it rendered nothing at all —
    // no bar, no notice — while the user searched a scanned contract for a word printed on it.
    // Silence here is indistinguishable from a born-digital document, so it is banned.
    const backend = mountIndicator({
      pagesText: 0,
      pagesRecognized: 0,
      pagesImageOnly: 0,
      pagesSkipped: 0,
    });
    await settle(backend);
    expect(backend.callsTo("get_index_status")).toHaveLength(1);
    const notice = await screen.findByRole("status");
    expect(notice).toHaveTextContent(/No searchable text was found on 10 pages/i);
  });

  it("speaks when the record predates the text-layer count", async () => {
    // A status written by an older build has no `pagesText`. Guessing "text layer" from an absent
    // field is exactly how the silence shipped, so the unknown case is reported rather than assumed.
    const backend = mountIndicator({
      pagesRecognized: 0,
      pagesImageOnly: 0,
      pagesSkipped: 0,
    });
    await settle(backend);
    expect(backend.callsTo("get_index_status")).toHaveLength(1);
    expect(await screen.findByRole("status")).toHaveTextContent(/No searchable text/i);
  });

  it("gives the engine's own reason when recognition read words it could not trust", async () => {
    // The confidence floor is where D20's German page could plausibly have gone: words read, none
    // reaching 30%, so nothing indexed. "Nothing to recognise" would be the wrong sentence.
    mountIndicator({
      pagesImageOnly: 1,
      imageOnlyReason:
        "text recognition read 12 word(s) but none reached the 30% confidence floor (best 21%)",
    });
    const notice = await screen.findByRole("status");
    expect(notice).toHaveTextContent(/1 page had no text to recognise/i);
    expect(notice).toHaveTextContent(/30% confidence floor/i);
  });

  it("names the language problem instead of pretending the pages were empty", async () => {
    // D-C8 / Q3. An unbundled language is not "no text": the pages may be full of words this build
    // cannot read. Collapsing the two would tell the user their scanned document is blank.
    mountIndicator({ languageUnavailable: "deu" });
    const notice = await screen.findByRole("status");
    expect(notice).toHaveTextContent(/language is not bundled/i);
    expect(notice).not.toHaveTextContent(/no text to recognise/i);
  });

  it("reports pages it could not read, separately from pages that were empty", async () => {
    mountIndicator({ pagesRecognized: 2, pagesImageOnly: 0, pagesSkipped: 4 });
    const notice = await screen.findByRole("status");
    expect(notice).toHaveTextContent(/2 pages|Text recognised on 2 pages/i);
    expect(notice).toHaveTextContent(/4 pages could not be read/i);
  });

  it("replaces the progress line with the outcome when the run finishes", async () => {
    // D20's other half. Indexing starts from `open_document`, so the pane is already mounted by the
    // time the last page is recognised: a run that only *stored* its terminal status was never seen,
    // and the bar sat at "Indexing 8 / 8" indefinitely. The `index://status` event is what turns the
    // stored status into a visible line, and it must be routed by document so a terminal event for
    // another document cannot overwrite this pane.
    const backend = mountIndicator({ state: "running", done: 3, total: 8 });
    expect(await screen.findByRole("status")).toHaveTextContent(/Indexing 3 \/ 8/i);
    const before = backend.eventListenCount();
    expect(before).toBeGreaterThanOrEqual(2);

    await act(async () => {
      backend.emitEvent("index://status", {
        docId: "doc-1",
        status: { state: "done", done: 8, total: 8, pagesRecognized: 8 },
      });
    });

    await waitFor(() =>
      expect(screen.getByRole("status")).toHaveTextContent(/Text recognised on 8 pages/i),
    );
    expect(screen.queryByText(/Indexing 8 \/ 8/i)).toBeNull();
  });

  it("ignores a terminal event for a different document", async () => {
    // Two documents can be indexing at once; a pane showing one must not be told about the other.
    const backend = mountIndicator({ state: "running", done: 1, total: 8 });
    expect(await screen.findByRole("status")).toHaveTextContent(/Indexing 1 \/ 8/i);

    await act(async () => {
      backend.emitEvent("index://status", {
        docId: "doc-2",
        status: { state: "done", done: 99, total: 99, pagesRecognized: 99 },
      });
    });

    expect(screen.getByRole("status")).toHaveTextContent(/Indexing 1 \/ 8/i);
  });

  // Ruled 2026-12-09: the notice is per document, names the reason, and must never suppress the
  // fact that some pages DID succeed. These three rows are the sentences the ruling names.
  it("says which pages succeeded and which did not, on a mixed document", async () => {
    mountIndicator({
      state: "done",
      done: 2,
      total: 2,
      pagesRecognized: 1,
      pagesImageOnly: 1,
      imageOnlyReason: 'text recognition read 4 word(s) but none reached the 30% confidence floor (best 12%)',
    });
    const line = await screen.findByRole("status");
    expect(line).toHaveTextContent(/Text recognised on 1 page/i);
    expect(line).toHaveTextContent(/1 page had no text to recognise/i);
    expect(line).toHaveTextContent(/confidence floor/i);
  });

  it("reports a partially recognised document rather than calling the whole run a failure", async () => {
    mountIndicator({
      state: "done",
      done: 8,
      total: 8,
      pagesRecognized: 3,
      pagesSkipped: 5,
      skippedReason: "OCR_FAILED: text recognition failed: engine exited 1",
    });
    const line = await screen.findByRole("status");
    expect(line).toHaveTextContent(/Text recognised on 3 pages/i);
    expect(line).toHaveTextContent(/5 pages could not be read/i);
    expect(line).toHaveTextContent(/OCR_FAILED/i);
  });

  it("still names a reason when only some pages failed", async () => {
    mountIndicator({
      state: "done",
      done: 4,
      total: 4,
      pagesRecognized: 3,
      pagesSkipped: 1,
      skippedReason: "OCR_FAILED: text recognition failed: bad_alloc",
    });
    expect(await screen.findByRole("status")).toHaveTextContent(/bad_alloc/i);
  });

  it("still shows progress while a run is in flight", async () => {
    // Q5, kept intact: the done-state line must not have replaced the running indicator.
    mountIndicator({ state: "running", done: 3, total: 12 });
    const notice = await screen.findByRole("status");
    expect(notice).toHaveTextContent(/Indexing 3 \/ 12/i);
  });
});

    // D-A12: the hit carries `annotation_id` so the click can select the row, not just
    // scroll to the page. Dropping the id here would still look right -- the viewer would
describe("SearchPane", () => {
  it("resolves an annotation hit to both its page and its annotation id", async () => {
    // D-A12: the hit carries `annotation_id` so the click can select the row, not just
    // scroll to the page. Dropping the id here would still look right -- the viewer would
    // jump to the correct page -- which is exactly why it needs an assertion rather than a
    // read of the click handler.
    const { opened } = mount([
      {
        documentId: "doc-1",
        page: 4,
        snippet: "a [needle] here",
        origin: "annotation",
        annotationId: "ann-7",
      },
    ]);

    await userEvent.type(screen.getByRole("searchbox"), "needle");
    const hit = await screen.findByRole("button", { name: /needle/ });
    await userEvent.click(hit);

    await waitFor(() => expect(opened).toHaveLength(1));
    expect(opened[0]).toEqual({ page: 4, annotationId: "ann-7" });
  });

  it("passes no annotation id for a document hit", async () => {
    // The null case is asserted too: a document hit must not acquire an id, or the viewer
    // would try to select an annotation that does not exist.
    const { opened } = mount([
      {
        documentId: "doc-1",
        page: 2,
        snippet: "the [needle] is here",
        origin: "document",
        annotationId: null,
      },
    ]);

    await userEvent.type(screen.getByRole("searchbox"), "needle");
    await userEvent.click(await screen.findByRole("button", { name: /needle/ }));

    await waitFor(() => expect(opened).toHaveLength(1));
    expect(opened[0]).toEqual({ page: 2, annotationId: null });
  });
});

/**
 * The search pane's own answer to an empty result (D21, correction 2 of 2026-12-10).
 *
 * On 1.6.0 the line under the search box was *only* the static hint — "No matches. Text is indexed
 * when a document is opened, so a document added before now may still be indexing" — while the page
 * in front of the user had been recognised, found to contain no separable ink, and filed image-only.
 * The sentence that explained the empty list was rendered in the content pane, a different column.
 * The user read the hint, waited for an index that had already finished, and reported the product
 * as having told them nothing, twice.
 *
 * So the assertion is not "the outcome line exists somewhere in the application" — it already did.
 * It is that the *search pane* carries it, next to the box whose empty result it explains.
 */
describe("SearchPane answers an empty result with the document's own reason", () => {
  function mountWithStatus(status: Partial<IndexStatus> | null) {
    const backend = installFakeBackend();
    backend.on("search", () => []);
    backend.on("get_index_status", () => (status === null ? null : {
      state: "done",
      done: 1,
      total: 1,
      ...status,
    }));
    render(
      <SearchPane docId="doc-1" entries={[ENTRY]} onOpenHit={() => {}} />,
    );
    return backend;
  }

  it("says the page had no text to recognise, not merely that nothing matched", async () => {
    // The exact shape my probe produced for a shadowed passport page under the default threshold:
    // one page, recognised, zero words. Before this change the pane said only "may still be
    // indexing", which is false — the run had finished.
    mountWithStatus({
      pagesText: 0,
      pagesRecognized: 0,
      pagesImageOnly: 1,
      pagesSkipped: 0,
      imageOnlyReason: "text recognition found no words on the page",
    });
    await userEvent.type(screen.getByRole("searchbox"), "Passport");
    const notice = await screen.findByRole("status");
    expect(notice).toHaveTextContent(/1 page had no text to recognise/i);
    expect(notice).toHaveTextContent(/found no words on the page/i);
    // The static hint may stay as a second paragraph, but it must no longer be the whole answer.
    expect(notice).not.toHaveTextContent(/may still be indexing/i);
  });

  it("keeps the static hint when the open document is born-digital", async () => {
    // The hint is still the honest answer when the document has a text layer and the query simply
    // is not in it. Suppressing it there would replace one wrong silence with another.
    mountWithStatus({ pagesText: 1, pagesRecognized: 0, pagesImageOnly: 0, pagesSkipped: 0 });
    await userEvent.type(screen.getByRole("searchbox"), "Passport");
    expect(await screen.findByText(/may still be indexing/i)).toBeInTheDocument();
    expect(screen.queryByText(/no text to recognise/i)).toBeNull();
    // The reason paragraph carries `role="status"`. Asserting the role is gone, rather than that one
    // phrase is, is what makes this a test of the Q4 silence rule: measured, a mutant that emitted
    // *any* fallback sentence here slipped past a phrase-only assertion.
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("falls back to the hint when nothing is open", async () => {
    // A search over a library with no document selected has no per-document outcome to report, and
    // inventing one would be worse than the hint.
    mountWithStatus(null);
    await userEvent.type(screen.getByRole("searchbox"), "Passport");
    expect(await screen.findByText(/may still be indexing/i)).toBeInTheDocument();
  });
});

/**
 * The indexing trace surface (D22).
 *
 * The trace exists because two causes were guessed at and retracted: nothing on the user's machine
 * could say which path indexing took for a specific document. The pane now shows that line on
 * demand, and names the file it came from so a report can include it.
 *
 * The negative half matters as much as the positive: the line must not be on screen before it is
 * asked for, or it becomes noise the user learns to ignore — which is the failure mode that hid
 * the *real* message in P3.5.
 */
describe("SearchPane indexing trace", () => {
  it("shows the trace for the open document only after the user asks", async () => {
    const backend = installFakeBackend();
    backend.on("search", () => []);
    backend.on("get_index_trace_path", () => "C:/AppData/DocuPro/index-trace.log");
    backend.on("get_index_trace", () => ({
      kind: "line",
      line: "ts=1 doc=doc-1 outcome=skipped reason=no_pages",
    }));

    render(<SearchPane docId="doc-1" entries={[ENTRY]} onOpenHit={() => {}} />);

    // Not shown until asked: the button is the only thing present.
    expect(screen.queryByTestId("index-trace-line")).toBeNull();

    await userEvent.click(screen.getByRole("button", { name: /show indexing trace/i }));

    await waitFor(() =>
      expect(screen.getByTestId("index-trace-line").textContent).toBe(
        "ts=1 doc=doc-1 outcome=skipped reason=no_pages",
      ),
    );
    // The location is named, so "send us a log" is a path the user can actually find.
    expect(screen.getByText("C:/AppData/DocuPro/index-trace.log")).toBeTruthy();
    expect(backend.callsTo("get_index_trace")).toHaveLength(1);
  });

  it("says there is no trace yet instead of showing nothing", async () => {
    const backend = installFakeBackend();
    backend.on("search", () => []);
    backend.on("get_index_trace_path", () => "C:/AppData/DocuPro/index-trace.log");
    backend.on("get_index_trace", () => ({ kind: "noLine" }));

    render(<SearchPane docId="doc-1" entries={[ENTRY]} onOpenHit={() => {}} />);
    await userEvent.click(screen.getByRole("button", { name: /show indexing trace/i }));

    // An empty pane would be indistinguishable from a backend that returned nothing because it
    // failed, which is the shape this whole change exists to remove.
    await waitFor(() =>
      expect(screen.getByTestId("index-trace-line").textContent).toBe(
        "no trace yet for this document",
      ),
    );
  });

  /**
   * D27. The operator saw "no trace yet for this document" while the file had never been
   * written. Those are different facts and the pane must not present one as the other.
   */
  it("says the trace could not be written, not that there is no trace yet", async () => {
    const backend = installFakeBackend();
    backend.on("search", () => []);
    backend.on("get_index_trace_path", () => "C:/AppData/DocuPro/index-trace.log");
    backend.on("get_index_trace", () => ({
      kind: "failed",
      error:
        "the index trace could not be written to C:\\Users\\Atif\\AppData\\Roaming\\com.docupro.app\\index-trace.log: Access is denied. (os error 5)",
    }));

    render(<SearchPane docId="doc-1" entries={[ENTRY]} onOpenHit={() => {}} />);
    await userEvent.click(screen.getByRole("button", { name: /show indexing trace/i }));

    await waitFor(() =>
      expect(screen.getByTestId("index-trace-line").textContent).toContain(
        "the index trace could not be written to",
      ),
    );
    expect(screen.getByTestId("index-trace-line").textContent).toContain("os error 5");
    expect(screen.getByTestId("index-trace-line").textContent).not.toContain("no trace yet");
  });

  it("offers no trace when no document is open", () => {
    const backend = installFakeBackend();
    backend.on("search", () => []);
    backend.on("get_index_trace_path", () => "C:/AppData/DocuPro/index-trace.log");

    render(<SearchPane docId={null} entries={[ENTRY]} onOpenHit={() => {}} />);
    expect(screen.queryByRole("button", { name: /show indexing trace/i })).toBeNull();
  });
});

/**
 * A run that could not start must name the installation, not the document.
 *
 * `mark_failed_because` now stores the engine's own sentence. These assert the second half: that
 * the sentence reaches the screen on every shape of record, because storing it and not printing it
 * is how this bug survived five installers. Measured 2026-12-11: with the reason stored, the pane
 * still rendered "the pages may be images without a text layer" — a false statement about a file
 * that was fine.
 */
describe("describeIndexOutcome when the run could not start", () => {
  const REASON =
    "the OCR engine is unavailable: the bundled text-recognition engine is missing from C:/DocuPro/resources/ocr/tesseract.exe";

  it("prints the engine's sentence when no page was ever attempted", () => {
    // A run that aborts before page 1 records zero skipped pages, so attaching the reason only to
    // `failed > 0` dropped it entirely.
    expect(describeIndexOutcome(0, 0, 0, 1, null, 0, REASON)).toBe(
      `Indexing could not run (${REASON}).`,
    );
  });

  it("prints it even when the record says zero pages", () => {
    expect(describeIndexOutcome(0, 0, 0, 0, null, 0, REASON)).toBe(
      `Indexing could not run (${REASON}).`,
    );
  });

  it("prints it even if an older record left a text-layer count behind", () => {
    // Suppression by `pagesText > 0` is only right when nothing explains the counters. A stored
    // reason is an explanation, and hiding it is the silence this branch exists to remove.
    expect(describeIndexOutcome(0, 0, 0, 5, null, 3, REASON)).toBe(
      `Indexing could not run (${REASON}).`,
    );
  });

  it("still says nothing for a document whose text layer did the work", () => {
    // The regression this must never cause: a normal born-digital document must stay quiet (ruled
    // Q4), or the line becomes noise the user learns to ignore.
    expect(describeIndexOutcome(0, 0, 0, 5, null, 5, null)).toBeNull();
  });

  it("still says nothing when there is genuinely nothing to report", () => {
    expect(describeIndexOutcome(0, 0, 0, 0, null, 0, null)).toBeNull();
  });
});
