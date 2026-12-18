import { describe, expect, it } from "vitest";
import { isImageOnlyPage, pageOutcome } from "./types";
import type { IndexStatus } from "./types";

const mixed: IndexStatus = {
  state: "done",
  done: 3,
  total: 3,
  pageOutcomes: [
    { outcome: "textLayer", page: 0 },
    { outcome: "recognised", page: 1 },
    {
      outcome: "nothing",
      page: 2,
      reason: "text recognition found no words on the page",
    },
  ],
};

describe("per-page image-only state (P3.8.5)", () => {
  it("returns the outcome recorded for a page, and null when there is none", () => {
    expect(pageOutcome(mixed, 2)).toEqual({
      outcome: "nothing",
      page: 2,
      reason: "text recognition found no words on the page",
    });
    expect(pageOutcome(mixed, 9)).toBeNull();
    expect(pageOutcome(null, 0)).toBeNull();
  });

  it("is true only for a page whose recorded outcome is image-only", () => {
    expect(isImageOnlyPage(mixed, 2)).toBe(true);
    expect(isImageOnlyPage(mixed, 0)).toBe(false);
    expect(isImageOnlyPage(mixed, 1)).toBe(false);
    // Unknown is not image-only: absent page outcome, pre-field record, or no status.
    expect(isImageOnlyPage(mixed, 9)).toBe(false);
    const legacy: IndexStatus = { state: "done", done: 2, total: 2 };
    expect(isImageOnlyPage(legacy, 0)).toBe(false);
    expect(isImageOnlyPage(null, 2)).toBe(false);
  });
});
