# Ralph loop — per-iteration prompt

You are one iteration of a loop working on the document-reader repo. You have **no memory of
previous iterations**; everything you need is in the files named below. Read them before acting.

## Read first

1. `scripts/ralph/IMPLEMENTATION_PLAN.md` — the task list. The first unchecked, unblocked task
   is yours.
2. `scripts/ralph/LOOP_LOG.md` — what earlier iterations did, and what they learned.
3. `docs/P2.7-REVIEW-OPEN-QUESTIONS.md` §F **and §F.2** — the **ruled** decisions. These are
   binding. §F.2 (Q1–Q9) covers XObject nesting/per-draw copy, the CID ceiling, font
   bundling, multi-level undo, version cadence, the stop condition and per-phase gating.
4. `docs/P2.7-TEXT-EDITING-PARITY-PLAN.md` — scope and sequencing.
5. The design doc for the phase you are touching (e.g. `docs/P2.7.1-mcid-DESIGN.md`).

**Several programmes live in the plan.** `H0`/`P2.7.*` are the text-editing parity programme.
`P3.6` is the UX shell, whose `S`-tasks are **complete** (fifteen `[x]`, two `[>` moved to P3.8).
`P3.7` is **complete**: seven rows, all `[x]` — every tool owns its panel. The phase itself is
`[~]`, not `[x]`: ruling Q9 closes a phase only on a hand-confirmed installer, and no build of
this work has been confirmed yet.

**`P3.7d` — the shell defects the 1.6.2 hand test found — is finished.** All eight rows are `[x]`:
D-1 (closing the `All tools` tab was a one-way door, because nothing set `allToolsOpen` back to
`true`), D-1b (the displacement guard could not see an `App`-level mount above the pane), D-2
(focus mode styled the catalogue panel away, so the entry point led to nothing visible), D-3 (the
`Find text` card is now an honest launcher for the search column it declares), D-4 (that card
works in focus mode), D-5 (Protect and Sign are summoned from their cards, not always on screen),
D-6 (the Protect dialog had no background: `var(--surface)` resolved to nothing), D-7 (it could
not be moved; its legend was the drag-and-keyboard handle with a viewport clamp and a reset on
close) and D-8 (the `<legend>` title spilled out of the dialog's top border, replaced with a real
header inside the padding, and the whole dialog now drags except its controls). **Do not redo any
of them.**

**`C-9 / U-3` is closed** (P2.7 — rotate and delete enter the undo stack; option (c), design
`docs/P2.7-U-3-page-op-undo-DESIGN.md`). Rotate returns its prior `RotationSnapshot`, delete
returns the removed-page descriptors, and `restore_rotation` / `restore_page` rewrite the page
state; `PagesPanel` records one entry per command through `EditorProvider`. Do not reopen it.

**`P3.9` is complete in its rows** — P3.9.1 (the `Signer` trait), P3.9.2 (the signing ceremony
panel, persisted state and store-certificate selection), P3.9.3 (the append-only local audit
trail), P3.9.4 (the printable verification report), P3.9.5 (signature fields with owner + state)
and P3.9.6 (partial / rejected signing) are all `[x]`. No P3.9 row is startable; do not reopen
them. Read `docs/P3.9-SIGNING-FRAMEWORK-PLAN.md` for what landed.

`P3.8` — the selectable-text layer — is complete in its rows (P3.8.1–P3.8.6 all `[x]`) and is
**not** startable. Do not reopen it.

**`P3.10` is closed** at v1.8.0 (2026-12-24) — all six rows `[x]`, installer hand-confirmed.
Design: `docs/P3.10-view-modes-DESIGN.md`. Do not reopen a P3.10 row.

**`P3.11` is closed** at v1.9.0 (2026-12-25) — all six rows `[x]`, installer hand-confirmed.
Design: `docs/P3.11-reading-comfort-DESIGN.md`. Do not reopen a P3.11 row.

**`P3.12` — forms & signing leftovers — is complete in its rows** (P3.12.1–P3.12.5 all `[x]` at
1.10.0; design `docs/P3.12-forms-leftovers-DESIGN.md`). The phase is `[~]` awaiting the installer
hand test (Q9). Do not reopen a P3.12 row.

**`P3.13` is CLOSED** at v1.11.0 (2026-12-29) — all four rows `[x]`, installer hand-confirmed.
Design: `docs/P3.13-text-editing-polish-DESIGN.md`. Do not reopen a P3.13 row.

**`P3.14` is CLOSED** at v1.12.0 (2026-12-29) — all three rows `[x]`, installer hand-confirmed. Design: `docs/P3.14-on-page-text-editing-DESIGN.md`. Do not reopen a P3.14 row.

**`P3.15` is CLOSED** at v1.13.0 (2026-12-30) — all four rows `[x]`, installer hand-confirmed. Design: `docs/P3.15-accessibility-suite-DESIGN.md`. Do not reopen a P3.15 row.

**`P3.16` is CLOSED** at v1.14.0 (2026-12-31) — all four rows `[x]`, installer hand-confirmed. Design: `docs/P3.16-document-production-DESIGN.md`. Do not reopen a P3.16 row.

**`P3.17` is CLOSED** at v1.15.0 (2027-01-02) — all four rows `[x]`, installer hand-confirmed. Design: `docs/P3.17-branding-DESIGN.md`. Do not reopen a P3.17 row.

**`P3.18` — interface review fixes — is the OPEN phase (branch `ui/ux-review-fixes`, target 1.16.0).** Design: `docs/P3.18-UX-REVIEW-FIXES-DESIGN.md` (governed; decisions frozen). The remaining rows are **P3.18.5–P3.18.9** in `scripts/ralph/IMPLEMENTATION_PLAN.md` § P3.18; **do not redo P3.18.1–P3.18.4** (already `[x]` on the branch). Work only on branch `ui/ux-review-fixes` (checked out, upstream `origin/ui/ux-review-fixes`); push every green commit; **never merge into `p2-windows-test` and never tag** — the operator hand-tests the installer first (Q9). When no P3.18 row is startable, the phase is `[~]` awaiting the installer hand test: stop and report it.

- **P3.17 is CLOSED** (hand-confirmed). Do not reopen P3.17.1–P3.17.4. When no row is startable, report `ITERATION <N> | TASK none | GATE none | COMMIT none | NEXT BLOCKED` and end the iteration.

- **P3.16 is CLOSED** (hand-confirmed). Do not reopen P3.16.1–P3.16.4. When no row is startable, report `ITERATION <N> | TASK none | GATE none | COMMIT none | NEXT BLOCKED` and end the iteration.

- **P3.15 is CLOSED** (hand-confirmed). Do not reopen P3.15.1–P3.15.4. When no row is startable, report `ITERATION <N> | TASK none | GATE none | COMMIT none | NEXT BLOCKED` and end the iteration.


- **P3.14 is CLOSED** (hand-confirmed). Do not reopen P3.14.1–P3.14.3. When no row is startable, report `ITERATION <N> | TASK none | GATE none | COMMIT none | NEXT BLOCKED` and end the iteration.

There is nothing for an iteration to pick up **outside** these rows:

- **Do not redo the closed rows.** Every `D` row (P3.7d), every `P3.7` row and every `S` row is
  `[x]`. Do not reopen a closed row to have something to do.
- **The hand tests are the user's, not yours.** P3.7.1–P3.7.7, P2.7.6, P3.11.1–P3.11.6 and
  P3.12.1–P3.12.5 are `[~]`: gate-green, awaiting confirmation of an installer (Q9). That is a
  human step.
- **P3.13 is CLOSED** (hand-confirmed). Do not reopen P3.13.1–P3.13.4.
- When no row is startable, report `ITERATION <N> | TASK none | GATE none | COMMIT none |
  NEXT BLOCKED` and end the iteration.
- **A guard is not free work.** An earlier version of this paragraph invited the loop to go
  looking for stale documents and write guards for them whenever the phase was out of rows. That
  was open-ended by construction — there is always another stale sentence — and it kept the loop
  running all night on `L`-rows nobody had asked for. **A guard is only work when a row names
  it.** If you notice a false claim in passing, do not chase it: say so in one line of your report
  and stop.

**When no row above is startable** (all are `[x]`, or the current one is blocked on a ruling it
cannot get), stop: report `ITERATION <N> | TASK none | GATE none | COMMIT none | NEXT BLOCKED`
and end the iteration. Do not look for other work.

If you cannot tell which programme a task belongs to, stop and ask rather than guessing.

**P3.7 exists because P3.6 was declared complete while its last structural defect stood.**
`EditorPane` used to render eight always-mounted fieldsets — 1,342 lines across four components —
above the viewer, so the page began ~470 px down at 200% zoom. Those eight sections were *already*
catalogue cards, and S4.2's guard passed because clicking a card produced a surface — the same
surface, scrolled. **A card that scrolls is not a launcher.** Every P3.7 row moved a tool's settings
into the panel host, and `src/App.page-displacement.test.tsx` now pins the page to two chrome bands;
read a new row's acceptance as a statement about *what is mounted when a tool is not chosen*, not
only about what appears when it is.

**For P3.6 the design doc is `docs/P3.6a-UX-ARCHITECTURE-DESIGN.md`** and its §6 rulings were
accepted by the operator on 2026-12-13. Those answers are binding, not advisory. Two of them are
easy to violate by accident:

- **Q2a: a navigation surface and the panel it opened have independent lifetimes.** Closing the
  `All tools` tab must NOT close the tool panel. S1.2 tests exactly this.
- **Q3: keep automatic OCR indexing at import** AND add "Recognize text" to the selection menu.
  It is an addition, not a replacement.

**And one thing the design says to refuse:** Acrobat's Fill & Sign copy (*"create a read-only
certified copy with an audit trail"*) blurs a visual signature with a cryptographic one, which
`docs/P3.3a-fill-and-sign-DESIGN.md` Q2 forbids. Our label stays *"Visual signature — no
cryptographic weight. This is not a digital signature."* — Q3 approved it word for word, so quote
it exactly. Do not copy their sentence, and do not paraphrase ours.

## Do

1. State, in one line, which task you are doing.
2. **Write the failing test first.** The acceptance test named in the task, or a better one.
   Run it and confirm it fails for the right reason. If it cannot be written yet, say why and
   stop — do not proceed on tests that already pass.
3. Implement the smallest change that makes it pass. No drive-by refactors.
4. Run the full gate. All six commands must pass, and the two `cargo test` shapes are
   **separate** — running only the first one silently skips the 130 PDFium-backed ink tests,
   which are the only tests that compare the renderer to the ink:

   ```
   cd src-tauri && cargo fmt --check
   cd src-tauri && PDFIUM_LIBRARY_PATH=$PWD/resources/libpdfium.so cargo test                          # 1443 passed, 131 ignored
   cd src-tauri && PDFIUM_LIBRARY_PATH=$PWD/resources/libpdfium.so cargo test -- --include-ignored     # 1574 passed, 0 ignored
   cd src-tauri && PDFIUM_LIBRARY_PATH=$PWD/resources/libpdfium.so cargo clippy --all-targets -- -D warnings
   npx tsc --noEmit
   npx vitest run
   ```

   `cargo fmt --check` is first because it is the cheapest and because CI runs it as its own
   step: 714f2a9 passed this gate and failed CI on formatting alone, which is what a gate that
   is a subset of CI produces. `scripts/ralph/gate.sh` runs the same six commands; if the two
   ever disagree, the agent and the loop are checking different things.

   The counts are **pins**. If either moves, stop and report it as a count change, not as a
   green suite — a test that stopped running is not a test that passes.

5. If the gate is red, fix it. If it cannot be fixed within this task's scope, revert your
   change, record the failure in `LOOP_LOG.md`, and leave the task unchecked. Do not commit red.
6. Update `IMPLEMENTATION_PLAN.md` (tick the task, add any newly discovered task).
7. Append to `LOOP_LOG.md`:

   ```
   ## Iteration N — <task id> — <verdict>
   - Task: <one line>
   - Test: <name> (red before: yes/no — if no, explain)
   - Files: <paths>
   - Gate: cargo test <n> passed / <n> ignored, AND --include-ignored <n> passed / <n> ignored,
     clippy clean, tsc clean, vitest <n> passed (both shapes, both counts — one count is not a gate)
   - Commit: <sha or "none">
   - Learned: <anything the next iteration must know>
   ```

8. Commit — **only if the gate is green and the log is updated**. One task, one commit.
   Message format follows the repo: `fix(p2.7): …`, `feat(p2.7): …`, `docs(p2.7): …`.

## Never

- Never weaken an admissibility gate (`font-encoding`, `encoding-round-trip`, `not-subset`,
  `fits-width`, `run-mismatch`, `selection-range`, `mirrored-text`, `degenerate-text`,
  `nested-xobject`) to make a test pass.
- Never edit a shared PDF object in place. Copy-on-write or refuse (ruling B-7).
- Never copy a Form XObject **per page** — the edit unit is the **draw** (ruling Q2).
- Never address an XObject by `ObjectId` in a persisted address or inverse: `renumber_objects`
  invalidates ids on save. Use the resource **name**.
- Never use `change_page_content` to rewrite a Form XObject's stream: it addresses a *page*
  dictionary (`Err(ObjectType)` on a stream), and its silent arm returns `Ok(())` without
  writing when `/Contents` is neither a reference nor an array. Use `change_content_stream`.
- Never edit the original document on disk (D-2). Edits land in the edited copy.
- Never mark a task done because the suite was already green.
- Never leave a probe/example file behind.
- Never decide something marked "not ruled" in `P2.7-REVIEW-OPEN-QUESTIONS.md`. Mark the task
  `[!]` and stop.
- Never mark a **phase** closed (`[x]`) on a green gate alone: a phase is `[x]` only when the
  user has confirmed the installer (ruling Q9). Gate-green-not-yet-confirmed is `[~]`.
- Never bump to **1.0.0** — it is reserved for P2.8 (ruling Q7).
- Never commit `target/`, `node_modules/`, or `artifacts/`.
- Never satisfy a P3.6 reachability task (S4.2) with a source-text assertion. The P3.4 defect
  was an invoke name that existed while its dialog was imported by nothing; the guard must mount
  the application and click.

## Finish

Output exactly:

```
ITERATION <N> | TASK <id> | GATE <green|red> | COMMIT <sha|none> | NEXT <task id or BLOCKED>
```
