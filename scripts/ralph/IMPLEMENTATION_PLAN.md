# Implementation plan — consumed by the Ralph loop

Source of truth for what to do next. The loop picks the **first unchecked task** whose
dependencies are met, does it, proves it, and checks it off.

Ruled decisions live in `docs/P2.7-REVIEW-OPEN-QUESTIONS.md` §F. Where this file and that
document disagree, that document wins.

Status legend: `[ ]` todo · `[~]` in progress **or gate-green-but-awaiting-installer confirmation** · `[x]` done · `[!]` blocked (needs a ruling)

Ruling **Q9** (2026-09-20): a phase is `[x]` only when its gate is green **and** the user has
confirmed the installer. Until then it is `[~]`. An untested phase must not be built upon.
Ruling **Q7**: one minor version bump per phase; **1.0.0 is reserved for P2.8**.

---

## H0. Rotation hotfix (B-3 — before any programme phase)

Separate commit. Revertible without touching the programme. Ruled: refuse now, transform later
under P2.7.4.

- [x] **H0.1** Add `Gate::RotatedText` (`rotated-text`) and refuse runs whose text matrix is not
      axis-aligned. Detect from `TextMatrixWalk.tm`: a run is rotated when the matrix has a
      non-zero off-diagonal component (or the horizontal scale vector is not parallel to the
      x-axis) beyond a small tolerance.
      Acceptance: a `Tm` of `[0 1 -1 0 300 100]` yields a run that refuses with
      `rotated-text`; an unrotated page is unchanged.
- [x] **H0.2** Ensure the refusal is *visible* rather than a silent skip: the run is still
      returned (so the picker can show it) and carries the gate name, so the UI can explain it.
      Acceptance: the existing gate-plumbing test pattern covers the new name.
- [x] **H0.3** Record the limitation in the plan (A7 disposition). Done: the gate message
      names the reason, `P2.7-TEXT-EDITING-PARITY-PLAN.md` A7 points at P2.7.4.
- [x] **H0.4** Commit as `fix(p2.7-hotfix): refuse rotated runs instead of measuring them on the
      wrong axis`.

## H1. Close P2.7.1 at 0.5.0

- [x] **T-1 (B-5) `Ts`.** Add `rise` to `TextMatrixWalk`, reset on `BT`, set by `Ts`, expose on
      `RawRun`, and use it in pairing (a raised run sits on a different baseline). Does **not**
      change `advance`.
      Acceptance: a fixture with `Ts 5` pairs to a box offset by 5pt; `advance` is unchanged.
      **Done.** `a_raised_run_pairs_to_the_box_offset_by_its_rise` fails if pairing reads the
      pen instead of the ink (`left: 0, right: 1`), so it is not a test that cannot fail.
- [x] **T-2 (B-6) PDFDocEncoding.** Replace `byte as char` with the real PDFDocEncoding table
      (per ISO 32000-1 Annex D, table D.2 — **not** the "Latin-1 plus 0xA0–0xFF exceptions"
      this line originally claimed, which is wrong: only `0xA0` is exceptional).
      If a byte cannot be decoded, treat the `ActualText` as absent and set
      `actual_text_preserved = false` rather than rewriting a different string.
      Acceptance: a fixture whose `ActualText` contains `0x80` decodes to `•` (bullet), not
      U+0080; an undecodable byte refuses to rewrite.
      **Done.** The table is exhaustive-tested byte by byte (`pdfdocencoding_table_matches_the_standard`),
      cross-checked against qpdf/poppler. Undefined codes are `0x7F`, `0x9F`, `0xAD` — not
      `0xA0`, which is the euro sign. `undecodable_actualtext_is_reported_not_rewritten` fails
      independently of the decoder change if the refusal branch is removed.
- [x] **T-3 (B-7) Copy-on-write for named `/Properties`.** Clone the named entry, repoint the
      `BDC`, rewrite the clone. Fall back to disclosure only if the clone cannot be made.
      Acceptance: two `BDC`s sharing `/P0` — editing one updates only that one; the other's
      `ActualText` is byte-identical after save.
      **Done.** `a_shared_named_property_is_cloned_not_rewritten_in_place` proves it in memory
      and again after `Document::save` + reload; `revert_removes_the_property_clone` proves undo
      takes the clone out (red if the cleanup block is disabled). Fresh key is `<name>_edit<N>`;
      the clone rides on the inverse as `propertyClone`, so undo repoints the `BDC`, drops the
      key and drops the object — an edit-then-undo leaves no orphan.
      **Reader bug found and fixed:** `Document::get_page_resources` returns the dictionary only
      for an *inline* `/Resources`, so on the usual file (indirect `/Resources`) no named
      `/ActualText` was visible to the locator at all. Reader and writer now share
      `page_properties_dict`.
- [x] **T-3b Regression fixture gap.** The P2.7.1 suite never exercised a page whose
      `/Resources` is an **indirect object** — the form real producers write — which is how the
      reader bug above stayed invisible. Audit the other page-resource readers (font lookup,
      `ensure_substitute_resource`, XObject lookup) for the same inline-only assumption and add
      an indirect-`/Resources` variant of an existing fixture to each.
      **Done.** New fixture `indirect-resources-inherited.pdf`: `/Resources` on the `/Pages`
      node, page 1 shadowing `/F1` with an inline dict, pages 2–3 inheriting one shared object.
      Audit result: the *read* paths (`get_page_fonts`, `FontMetrics::resolve`,
      `embedded_font_program`, `simple_widths`, `properties_slot`) all handle both forms; **two
      writers did not** and are fixed here:
      (1) `ensure_substitute_resource` wrote into `get_page_resources().1.first()`, i.e. the
      first *referenced* resources object up the `/Parent` chain. On a shadowing page that is
      the ancestor's dict, which the page cannot resolve — the edited run named `FS1` and
      stopped rendering; on an inheriting page it mutated an object two pages read (B-7
      violation). It now resolves the slot (`writable_resources_mut`) and gives the page a
      private copy of what it inherits.
      (2) `export::watermark` read only the page's *inline* `/Resources`, so on an inheriting
      page it built a fresh dict holding just its own font — dropping every font and XObject the
      page resolved — and reused the name `/F1`, redrawing the page's own text in Helvetica. It
      now uses the same resolver and its own name, `WmkFont`.
- [x] **T-4** Version bump to 0.5.0 (`Cargo.toml`, `package.json`, `tauri.conf.json`), release
      notes listing `Ts`, PDFDocEncoding, copy-on-write, and the MCID work.
      **Done.** Six carriers agree (`Cargo.toml`, `Cargo.lock`, `package.json`, both
      `package-lock.json` entries, `tauri.conf.json`) and `docs/RELEASE-NOTES.md` carries the
      0.5.0 section. `src-tauri/tests/release_version.rs` is the guard, because the checklist
      had already failed silently: `package-lock.json` was still at **0.2.1** while every other
      carrier said 0.4.5, which builds an installer named one version that reports another.
      `the_0_5_0_release_notes_cover_every_change_the_plan_claims` fails if any of the four
      shipped changes goes unmentioned.
- [x] **T-4b Release tag does not trigger the installer.** `.github/workflows/release-windows.yml`
      triggers on tags matching `v*`; both real releases were tagged `version-0.4.4`, which does
      **not** match. The 0.4.4 build fired only because the tag pointed at the branch head that
      was pushed in the same event; a `version-*` tag on any other commit gets no build and no
      release asset. Fix the glob (or adopt `v*` tags) before tagging 0.5.0.
      **Done — but the diagnosis above was wrong, and the fix is the opposite one.** `v*` *does*
      match `version-0.4.4`: GitHub's filter syntax says `*` matches any run of characters, and
      its own table spells out that `v2*` "matches branch and tag names that start with `v2`"
      (workflow-syntax § patterns-to-match-branches-and-tags). The 0.4.4 evidence agrees twice:
      the workflow has no `branches:` trigger, so its `event=push` run can only have come from
      the tag push, and the installer asset was published, which needs the ref to start with
      `refs/tags/v`. What was actually broken is that `v*` is too **wide** — it matches any tag
      starting with the letter v, and the attach guard (`refs/tags/v`) then publishes a release
      for each, so a stray `verify-ci` tag ships an installer named after itself. Trigger is now
      `v[0-9]*` + `version-[0-9]*` (both conventions, nothing else); the attach guard is
      `refs/tags/` (tag vs branch only — GitHub expressions cannot test the tag *name*), so the
      trigger globs are the single place that decides which tags are releases.
      `src-tauri/tests/release_workflow.rs` pins trigger, guard and the glob matcher itself.
- [x] **T-5** Commit the P2.7.1 body (code + fixtures + docs) as one feature commit, separate
      from H0.
      **Done — but the body's *code* was already committed** (2cb2f2f, 64ede4c, d187849, 31d523b,
      647b436, cd8321e), so the remaining work was the part no task had ever checked: whether the
      body's documents describe the code they ship. Three did not.
      (1) `P2.7.1-mcid-DESIGN.md` §4 cited `page_properties_dict`, a helper that does not exist;
      the resolver is `properties_slot`. (2) §8's acceptance table named
      `shared_actualtext_is_reported_not_rewritten`, which ruling B-7 **renamed** to
      `shared_actualtext_is_copied_before_it_is_rewritten` — and the rename took the T30
      *inline* multi-operand case with it, so an invariant the contract claims had no test.
      Restored as a real test on a new `actualtext-shared-inline.pdf` fixture (two `Tj` in one
      `/Span`); it is not vacuous — deleting the `span_is_this_operation` check fails it.
      (3) `P2.7-STOCK-TAKE.md` still reported `Ts` as absent and A7 as silently wrong after T-1
      and H0 shipped, and still listed "commit P2.7.1" as outstanding; `P2.7-TEXT-EDITING-PARITY-PLAN.md`
      still called A2/A3 **Missing** and dated its status to "uncommitted P2.7.1". All corrected
      against 0.5.0.
      `src-tauri/tests/docs_citations.rs` is the guard: it resolves every backticked snake_case
      citation in the design doc and stock take against the tree, checks §8 names running tests,
      and cross-checks the stock take's `Ts` claim against the walker. Deliberately excludes
      `P2.7-REVIEW-OPEN-QUESTIONS.md`, whose §A *quotes* stale names as the defects to fix.
- [x] **T-6 Extend the doc guard to the remaining phase docs.** `P2.7-REVIEW-OPEN-QUESTIONS.md`
      and `P2.7-TEXT-EDITING-PARITY-PLAN.md` are not covered by `docs_citations.rs`. The blocker is
      structural, not effort: the review doc quotes superseded identifiers *on purpose*, so a naive
      citation check would flag the record of the bug as the bug. Separate quoted-defect context
      from live claims (e.g. a `> Defect (fixed):` marker the guard skips), then add both docs.
      **Done.** `~~strikethrough~~` is the marker (the review already used it, and it reads as
      retraction to a human). `docs_citations.rs` now covers all four programme docs, and splits
      every citation into *live* (must resolve) and *retracted* (audit record, exempt). Four
      things had to change for the extension to be honest:
      (1) the guard **excludes itself** from the source set — its own header quotes the superseded
      `t27_char_spacing_is_in_the_pen_walk`, so without that it would have passed on its own
      prose; (2) §A's rows had no disposition at all, so the audit read as six live defects —
      each row now opens with **Fixed**/**Closed**/**Open** and the retracted wording is struck,
      enforced by `every_recorded_defect_states_its_disposition`; (3) two `file.rs:NNN` pointers
      had silently drifted (`textlocate.rs:901` is now `.first()`, `:919` is a struct field), so
      both are symbol citations now and `governed_docs_point_at_symbols_not_line_numbers` keeps
      them that way; (4) §E still promised `docs/P2.7-ADOBE-PARITY-PLAN.md`, a file B-1 renamed
      away — now `governed_docs_cite_only_paths_that_exist` (paths resolve against either the
      repo root or the crate root; a bare `x.rs` only has to name a real stem). Non-vacuity
      proved by mutation: unstriking A-2's stale name, adding a bogus plan citation, dropping
      A-6's marker, unstriking the stale §E path and renaming a file stem each fail exactly one
      test.

- [x] **T-7 Widen the H0 rotation refusal to `cm`.** H0 read rotation from `Tm` alone, but the
      renderer draws with `tm x ctm`. A page that rotates with `cm` and leaves `Tm` at the
      identity — a common producer shape, and the shape the app's own `watermark` writes — was
      still offered as editable with a horizontal `advance`: editable *and* mis-measured, the
      exact failure H0 exists to remove.
      Acceptance: a `cm` of `[0 1 -1 0 300 100]` with an identity `Tm` yields a run flagged
      rotated and refused with `rotated-text` on both the picker and write paths; a translating
      `cm` stays editable; a rotation undone by `Q` is not flagged.
      **Done.** `TextMatrixWalk` now tracks the CTM with a `q`/`Q` stack (only the CTM — the
      text-state parameters are reset by `BT`, not by `Q`, and stay as they were).
      `is_rotated` reads the composed `matrix_mul(tm, ctm)`. The CTM is still not folded into
      `origin`/`advance`, so this is strictly a refusal-widening: no measurement changed and no
      gate was relaxed. Non-vacuity proved by mutation — reverting `is_rotated` to `tm` alone
      fails `a_graphics_matrix_rotation_is_flagged_on_the_run` and
      `refuses_a_run_rotated_by_the_graphics_matrix`; dropping the `Q` restore fails
      `a_rotation_restored_by_q_does_not_flag_the_run`.

## H2. P2.7.3 XObjects → 0.6.0 — `[~]` gate green, installer confirmation **unrecorded** (Q9)

Design: `docs/P2.7.3-xobject-DESIGN.md` (frozen v1.0). Rulings: Q1 nesting/cycles, Q2 **per
draw**, Q3 private `/Resources` only when touched, Q6 grouped inverse from the start, B-7.
Do the tasks in order; each is one iteration and one commit.

- [x] **X1 Address model + discovery.** Commit `cdce29d`. `RunId.xobject_path` + TS mirror
      (empty = page, so 0.5.0 payloads and inverses keep their meaning); `locate_runs` descends
      `Do` → `/Subtype /Form` with per-key resource fallback; `Gate::NestedXObject`
      (`nested-xobject`) with a message naming depth or cycle and the way out; `mcid` dropped.
      Gate: `locates_runs_inside_a_form_xobject` (text `ALPHA`, non-empty path),
      `a_run_inside_a_nested_form_is_located` (depth 2 — distinguishes the level-by-level
      reading of Q1 from a one-level walk), `a_cycle_refuses_with_nested_xobject_and_is_visible`,
      `depth_nine_refuses_with_nested_xobject` (8 editable, 9 refused),
      `editing_a_placeholder_is_refused_with_nested_xobject`,
      `the_nested_xobject_gate_outranks_run_mismatch`. Mutation of `MAX_XOBJECT_DEPTH` to 1
      fails the depth-2 and depth-9 tests.
- [x] **X2 Copy-on-write per draw.** Clone each level along the path, outermost first; install
      each clone under a fresh name (`X1_edit1`, mirroring `fresh_property_name`) and repoint
      the enclosing `Do` at the clone. Copy `/Resources` **only** when the edit will touch it
      (font substitution or named-`/Properties`), and copy the enclosing resources before
      adding a name when they are shared by more than one page. Write the clone's stream with
      **`change_content_stream`, never `change_page_content`** (the latter addresses a page
      dictionary: it errors on a stream and has a silent `Ok(())` arm when `/Contents` is an
      unexpected type).
      Acceptance: `editing_one_draw_leaves_the_other_draw_byte_identical`;
      `editing_a_shared_form_on_one_page_leaves_the_other_page_untouched`;
      `a_nested_run_is_editable_and_only_its_draw_changes`;
      `a_substituted_font_gets_a_private_resources_dict`.
      Non-vacuity: replacing the clone with an in-place edit must fail the two "leaves
      untouched" tests. **Confirmed:** `clone_draw` returning no clones fails all three
      "leaves untouched" tests, `a_nested_run_is_editable_and_only_its_draw_changes`, and all
      three undo tests. Also green: `editing_a_form_run_writes_the_form_and_not_the_page_stream`
      (the page's text operands stay empty; only the `Do` changes).
- [x] **X3 Grouped inverse and undo.** Add `XObjectClone` and
      `ContentOperation.xobject_clones` + `xobject_path`, riding the existing `also` /
      `font_swap.also` / `property_clone` group rather than a new mechanism. Undo re-validates
      each `Do` (operator, operand is the `new_name` this edit wrote) before repointing, then
      restores bytes/font/`ActualText`/`BDC`, repoints `Do` to `old_name`, and removes the
      clone's name and object so edit-then-undo leaves no orphan.
      Acceptance: `undo_restores_the_do_and_drops_the_clone`;
      `undo_leaves_the_other_draw_untouched`; plus
      `undo_after_a_substitution_leaves_no_orphan` (`cloned_resources` is *observed* after the
      write, not predicted: the private dictionary is created lazily by the write path, and
      recording a copy that never happened would delete a dictionary still in use).
      **Confirmed:** deleting the `Do` restore fails both `undo_restores_the_do_and_drops_the_clone`
      and `undo_leaves_the_other_draw_untouched`.
- [x] **X4 Fixtures + version 0.6.0.** Commit `xobject-single`, `xobject-two-draws`,
      `xobject-two-pages`, `xobject-nested`, `xobject-cycle`, `xobject-depth-9`,
      `xobject-shared-resources` through `testpdf.rs` + `make_p24_fixtures.rs`. Bump the three
      version strings and `docs/RELEASE-NOTES.md` to 0.6.0. Update the parity matrix row A6
      `Missing → Have` **only after** the installer is confirmed (Q9); until then row A6 stays
      `Missing` and the task closes on a green gate, with the phase marked `[~]`.
      **A6 therefore stays `Missing` in both places** (`P2.7-STOCK-TAKE.md` and the parity
      plan), and the reason is now specific rather than general: no 0.6.0 installer
      confirmation exists in this repository to point at. This is not a claim that the phase is
      unproven — its gate is green and its X2/X3 acceptance tests run — it is that Q9 names a
      human step and nothing recorded that the step happened. Promoting A6 on "0.6.0 shipped"
      would be exactly the inference Q9 exists to prevent.
      **Done.** All seven fixtures are committed (751–2135 bytes, regenerated deterministically
      from the existing builders). Six carriers agree at 0.6.0 — `Cargo.toml`, `Cargo.lock`,
      `package.json`, both `package-lock.json` entries, `tauri.conf.json` — and
      `docs/RELEASE-NOTES.md` carries the 0.6.0 section.
      **The gap X1–X3 left was that no test ever read the committed artefacts.** Every
      XObject test built its document in memory, so a fixture the design doc promises but
      nobody generated would have gone unnoticed — the same defect class as a §8 table naming
      a test that does not run. `src-tauri/tests/xobject_fixtures.rs` closes it: five tests
      assert the §8 shape from disk (reachability at depth 1 and 2, the two draws and two
      pages, the cycle and depth-9 refusals reaching the picker as `nested-xobject`, and the
      shared indirect `/Resources` object), plus one that edits and **saves** a committed
      fixture and re-reads the clone — the only form edit in the suite that goes through
      `Document::save`, which is where a resource name `renumber_objects` invalidated would
      show. Mutating either the tree or the doc fails it: removing `xobject-cycle.pdf` fails
      `every_fixture_the_design_doc_names_is_committed`.
      The doc guard now covers the P2.7.3 §8 table too — it named ten tests and checked none;
      substituting a bogus name fails `the_design_doc_acceptance_table_names_tests_that_exist`.
      Row A6 stays `Missing` with the reason recorded (Q9), and `P2.7-STOCK-TAKE.md` is
      re-verified at 0.6.0 rather than still dated to 0.5.0.
      **Phase status: `[~]`** — gate green; Q9's installer confirmation is **not recorded
      anywhere in this repository**, and the phase cannot be closed on inference.
      Q9 requires all three of: a green gate; a named installer; and the user having run it.
      0.6.0 has the first. It has no recorded artefact id, no recorded SHA-256, and no
      recorded confirmation date. `docs/RELEASE-NOTES.md` §0.6.0 does record its acceptance
      evidence for 0.8.0 (run `40158689217`, artifact confirmed by the user 2026-10-25) and
      0.9.0 (run `40719287682`, artifact `12830611552`) — so the convention exists and 0.6.0
      is the one release that predates it. Three later phases (0.8.0, 0.8.1, 0.9.0) have been
      built on top of it, which Q9 forbids, so this is a live breach rather than a stale
      label. **It stays `[~]` until the user states the 0.6.0 installer was run.** Recording
      that a phase shipped is not the confirmation Q9 asks for, and this row must not be
      closed by the fact that it is three releases old.

## H3. Remaining phases

Version targets are ruled (Q7): one minor bump per phase. **1.0.0 is reserved for P2.8** — the
point at which text editing is declared complete. Never reach it by accident.

- [x] **D-1 Govern the P2.7.3 design doc with the citation guard.** `GOVERNED_DOCS` still lists
      only the four P2.7.1-era documents, so `P2.7.3-xobject-DESIGN.md`'s live claims are
      unchecked except for its §8 table (X4 added that). Adding it today fails
      `governed_docs_cite_only_paths_that_exist` on its bare `make_p24_fixtures.rs` citation:
      `cited_paths` only accepts a bare `x.rs` when it names a file stem under `src/` or
      `tests/`, and the generator lives in `examples/`. Fix the citation (write
      `examples/make_p24_fixtures.rs`) and widen the stem set to `examples/` in the same task,
      then add the doc. Blocked on nothing: it is a doc-and-guard task, not a phase build.
      **Done.** `GOVERNED_DOCS` now has five entries, and the stem set comes from a
      `crate_stems()` scan of `src/`, `tests/` **and** `examples/` — the previous set was built
      from `rust_sources()`, whose two roots are `src/` and `tests/`. The doc's citation is now
      `examples/make_p24_fixtures.rs`, the path form the P2.7.1 doc already uses.
      Non-vacuity, three ways: adding a bogus `ghost_generator.rs` fails the path test, renaming
      a live `locate_runs` mention to `locate_runs_all_levels` fails the identifier test (so the
      doc is genuinely *checked*, not merely listed), and a new
      `a_bare_stem_from_the_examples_directory_resolves` fails if the scan drops `examples/` —
      without it, widening the exemption would have "fixed" the same false positive while
      leaving the generator uncheckable.
- [x] **P2.7.4 Transforms → 0.8.1** (Q7 said 0.7.0; 0.8.0 published first, so 0.7.0 would
  be a semver downgrade) — Design doc frozen (`P2.7.4-transform-DESIGN.md`, committed
  `f566b58`). **Closed:** both items done, published at `v0.8.1`, and the installer is
  recorded as hand-confirmed in `docs/RELEASE-NOTES.md` §0.8.1 — artifact `12618531386` from
  run `40244727545` on `cb8693e`, 7,824,005 bytes, SHA-256 `7a201486…be0a17`. Q9 is satisfied
  on the record, so this row closes rather than sitting open.
  - [x] **Item 1, composition.** `RawRun::page_origin` (CTM applied to the text-space pen),
        `page_scale`, `advance_axis`, `up_axis`; `pair_run`, `locate_span`'s anchor and
        `assign_object_spans` now compare in page space. Text-space lengths are carried into
        page space in both `group_span`'s metric fallback and the write path's width gate.
        Translate/scale/flip runs are editable end-to-end; rotation still refuses, unchanged.
        Three mutations verified (revert composition → 27 failures; unscale the fallback and
        the write path → the two new tests fail).
  - [x] **Item 2, unblock rotation.** Replace the `rotated-text` refusal with correct
        measurement once 1 has landed. **Done**, in the 0.8.1 train (`a582abd` measured text
        in its own frame, `509ef24` rewrote the rotation tests, `2ddbb4f` added the acceptance
        proof). The refusal is gone: `a_rotated_run_is_editable_with_its_own_advance_as_quota`
        (`textedit.rs:3801`), `a_run_rotated_by_the_graphics_matrix_is_editable` (`:3843`), and
        `a_rotated_replacement_saves_and_its_inverse_restores_the_bytes`
        (`tests/textedit_gates.rs:2939`) assert the replacement case, not the refusal.
      H0/T-7 ship the refusal; this phase replaces it with measurement along the run's own
      advance axis. Measurement found a prerequisite defect: `RawRun::origin` is text-space and
      never composed with the CTM, so `translated_by_graphics_matrix` refuses as `run-mismatch`
      end-to-end while `a_run_translated_by_the_graphics_matrix_stays_editable` asserts it is
      editable by testing only the font gates (third vacuous guard in this codebase).
      Includes the rotation hotfix lineage (H0, T-7). Started 2026-10-25.
- [x] **P2.7.5 CID/Identity-H → 0.8.0** — **Unblocked 2026-10-25** by `docs/P2.7.5-cid-DESIGN.md`
      (202 lines, committed `f566b58`), which states C-4 explicitly as required. **Shipped in
      0.8.0**; gate and installer both recorded in `docs/RELEASE-NOTES.md` §0.8.0 (gate: CI run
      `40157718290` on `2199903`; installer: run `40158689217`, 7,827,785 bytes, hand-tested and
      accepted by the user 2026-10-25).
- [~] **P2.7.6 Embedding (≡ Stage 2 MECH-B) → 0.9.0** — **Unblocked 2026-10-26** by
      `docs/P2.7.6-embed-DESIGN.md` (390 lines, committed `3011108`), which carries C-5 as ruled
      (bundle Liberation + the OFL notice in the same task). **Shipped in 0.9.0.** Stays `[~]`,
      not `[x]`: `docs/RELEASE-NOTES.md` §0.9.0 is an explicitly **unpublished draft** whose own
      *Hand-test provenance* says the hand-tested installer (`40719287682`, artifact
      `12830611552`) was built from `dd8efce` and the tree has since moved 16 commits, including
      executable changes on the PDFium picker path (`44c9457`, `3ea86f5`) and the inline
      `/Resources` fix (`f9c75d5`). Q9 is unmet by the notes' own account, so this row is
      gate-green-awaiting-confirmation, which is exactly what `[~]` means.
- [x] **U-1 Multi-level undo / grouped transactions (C-6).** In scope, **before P2.8**, built
      once. Design the transaction as a group over `ContentOperation`, `FontSwap`,
      `PropertyClone` and `XObjectClone` so a future phase adds a leg rather than a mechanism.
      Also spans page operations and annotations.
      Acceptance: one XObject edit touching stream + `/Resources` + `/Properties` is **one**
      undo; **acceptances (a) and (c) delivered by X3; acceptance (b) is U-2**; the inverse
      refuses rather than partially applying when any leg fails validation.
      **Closed 2026-10-31. The mechanism is TS, not Rust, and the earlier note in this row
      named it wrongly — corrected below.**
      Where undo actually lives: `src/state/EditorProvider.tsx`, a per-document
      `{undo: StackEntry[], redo: StackEntry[]}` map (`:214`, ref at `:235`) written only by
      `push` (`:364`). One `push` is one visible undo, which is the grouping this row asked
      for: there is no per-leg undo to group because a leg is a closure inside one
      `StackEntry`, not a separate stack entry.
      (a) `undo_restores_the_do_and_drops_the_clone` (`textedit.rs:4784`) and
      `undo_leaves_the_other_draw_untouched` (`textedit.rs:5056`) — one stream + `/Resources` +
      `/Properties` edit is one undo, and the other draw is untouched. Wired end to end at
      `EditorProvider.tsx:551` (T5), whose entry carries the whole `ContentOperation` inverse.
      (c) `undo_after_a_substitution_leaves_no_orphan` (`textedit.rs:4993`) — `revert`
      (`textedit.rs:2515`) validates every `Do` leg before mutating any of them, so a stale leg
      refuses the whole undo. Confirmed in code rather than inferred: the check precedes the
      write in one pass.
      Annotations are covered by three separate `push` sites — create (`:399`), delete (`:432`,
      label `Delete ${kind}`), and text edit (`:462`, restoring the previous text rather than
      deleting the note).
      **What this row's "also spans page operations" clause does NOT have, and that is a
      separate defect, not a reason to keep U-1 open:** page operations do not record undo at
      all. `rotatePage` / `deletePages` reach the UI through `runDerived` in
      `src/components/PagesPanel.tsx`, which runs the operation, stores the returned path and
      never calls `push`. (The earlier note here cited `EditorPane.tsx:113`, `void label`, `:125`;
      that signature no longer exists — `runDerived` moved to `PagesPanel.tsx` in `e7275b2` and
      takes an `operation` thunk, not a discardable `label`. The conclusion is unchanged: it never
      pushes.) So rotate and delete pages are **not undoable today**,
      despite this row's clause saying they are. Filed as **U-3** in
      `docs/P2.7-TEXT-EDITING-PARITY-PLAN.md` under C-6 rather than here, because it is
      page-operation coverage and not transaction grouping — the grouping mechanism U-1
      specifies does not exist for pages to use, and adding it is a different task with a
      different test.
      Two further facts worth recording so the next reader is not misled by the old note:
      `src-tauri/src/editor/undo.rs` (`UndoStack`, `UndoEntry { label, bytes }`,
      `push(label, before: Vec<u8>, after: Vec<u8>)`) is **dead code** — referenced nowhere
      outside its own tests, and not on any edit path. And `EditorProvider` is a TSX component,
      not a Rust type; the earlier claim that `pages.rs` and `annotate.rs` route through it was
      wrong, and neither file records undo.
- [x] **P2.8 Line-level reflow → 1.0.0** — **Shipped 2026-11-02**, tag `v1.0.0` at `1e6bfd8`,
      hand-confirmed on the installer from dispatch `41461007177`. **Design-doc blocker cleared
      2026-10-31** by:
      `docs/P2.8-reflow-DESIGN.md`, 547 lines, frozen at `39d2b26` (the 460-line figure
      sometimes quoted is that commit's diff stat, not the file). Invariants live in
      `docs/P2.7-TEXT-EDITING-PARITY-PLAN.md` §4, not in this file, which has no `## 4`.
      **Both blockers this row was `[!]` for are now resolved, and the phase closed on the gate the
      process requires rather than on a green suite.** The history is kept because the shape of
      it recurs — a phase can be "blocked on a ruling" long after the code is finished, and the
      temptation is to tick it when the code lands.

      **§7.2 — RESOLVED 2026-10-31 by R10.** The prefix includes
      the kern for a run kern-positioned inside one `TJ` array; a run whose position also
      depends on a preceding `Tj` or a mid-array `Td`/`TD` is refused. Ruling it exposed a
      reader defect (`R10.1`) that is now T-8 below. Answering it also retired the risk that the
      guard (`9471313`) had been built on an unruled assumption: the rule is now stated, so the
      guard's expected positions can be checked against it rather than assumed to match.
      **§7.3 — RESOLVED 2026-10-31: the R5/R8 refusal strings.** R5's gate exists
      (`R5StraddlesLevels`). R8's does **not**, and the ruling was to delete rather than ship it
      unguarded: the refusal was implemented, no test could make it fire, and a `TJ` array cannot
      express a `Tf`/`BDC`/`Ts` between two strings, so the states R8 rejects are unreachable
      from a single array. §2.3.2 of the design doc records this. The question was reworded from
      "what string for R8" to "what, if anything, R8 refuses on a path that exists", and the
      answer was nothing.
      **The undo leg — landed as U-2.** U-1 acceptance (b): `ReflowOperation` is recorded but not
      replayable. Needed for a user-facing undo of a reflow; **not** needed for case (a)'s write.
      U-2 made a reflow-shaped write one undo that survives persistence to the UI.

## H4. P2.8 case (a) → 1.0.0 — task list

**Closed 2026-11-02. Every row below is ticked.** The instruction that governed the list is kept
verbatim, because it is what the ticks mean and it will govern H5:

Do these in order. Each is one iteration and one commit. **None is ticked**, and none may be
ticked on the ground that the suite was already green: where a test partly exists, the entry
names the **new assertion** and it must be shown **RED** against `b260966` (current HEAD) before
any implementation. A red run at `39d2b26` is also acceptable for entries whose subject predates
`b260966`. If an assertion cannot be made red, say so in `LOOP_LOG.md` and either tighten it or
record it as equivalent — do not tick the box.

Rulings this section obeys: Q7 (1.0.0 is reserved for P2.8), Q9 (no phase `[x]` without a
confirmed installer), C-2 (line-level only), and the parity plan's §4 invariants.

- [x] **R-1a Implement R10: the kerned `measured prefix`.** §7.2 was **ruled on 2026-10-31**
      (R10, `docs/P2.8-reflow-DESIGN.md`), so this is code, not a ruling. The rule: a run
      kern-positioned inside one `TJ` array has the kern in its prefix.
      Acceptance test first: `a_kerned_prefix_includes_the_kern`.
      Change the prefix arithmetic in `reflow_tj_array` so the kern is included. **No move and no
      new fixture** — this entry is arithmetic only.
      **NEW ASSERTION:** that the prefix `reflow_tj_array` computes for the kern-positioned
      fragment of `kerned-line.pdf` equals line origin + that fragment's ink x offset, i.e. that
      the kern is in it. No existing test states which side of §7.2 the code is on.
      **On the fixture, because the topology looks wrong and is not:** `kerned-line.pdf` has
      **no separate trailing run** on the target's baseline — line 1 is one `TJ` array whose kern
      sits *between* its own fragments, and line 2 is a second line reached by `Td`. That is
      **fine for this entry and fatal for a move**: R-1a asserts arithmetic on a prefix, which
      needs a known-correct prefix, not a run to displace. The move is R-4's job, against R-3's
      fixture. Do not build a fixture here.
      **Depends on T-8 only for a `Tz != 100` assertion. Proceed at `Tz 100`:** until the reader
      applies `Tz` to the kern, a kerned fixture at `Tz 50` measures 3 pt wrong. At `Tz 100` the
      two agree.
      **Partly exists — must be shown RED.** `a_kerned_lines_glyphs_are_where_iso_9_4_3_puts_them`
      (`9471313`) asserts ISO 9.4.3 *placement* against PDFium's grid and never calls the reflow
      path, so it is not evidence; the R10.2 mutation shows it cannot observe the reader either.
      **Done — one iteration, commit `feat(p2.8): include the TJ kern in the measured prefix`.**
      RED confirmed before the change: `moved_to` = 130.704 against the fixture's true tail ink at
      136.704, i.e. short by exactly the 6 pt kern. Mutation-verified afterwards by replacing the
      kern term in `reflow.rs` with `0.0`: `scripts/mutate.sh` reported **CAUGHT** (exit 0), and
      restoring the term returned the suite to green.
      **The finding this task existed to produce:** the kern belongs in `moved_to` but **not** in
      the `Td` offset — the number stays in the tail's `TJ` array and is applied there. Writing
      "the prefix" once in both places applied it twice, measured at 142.704. Recorded as **R10.3**
      in the design doc, because the two quantities are now deliberately unequal and a reader who
      "simplifies" them back into one will be wrong by the kern.

- [x] **R-1b Refuse a kern the walk cannot attribute.** Same ruling's other half: a run whose
      position also depends on a preceding `Tj`, or on a `Td`/`TD` issued after the array began,
      is **refused** rather than measured. **Depends on R-1a** for the arithmetic it declines to
      compute without — a refusal that guards arithmetic which does not exist yet guards nothing.
      Acceptance test first: `a_kern_that_spans_a_tj_or_mid_array_td_refuses`.
      **NEW ASSERTION:** that a run positioned by a `Tj` before it, or by a mid-array `Td`, is
      refused with the R10b arm rather than measured. **Synthetic run pair, no new fixture** — the
      states are unreachable from the committed fixtures by construction, which is exactly why
      they must be built as runs rather than found as files.
      **Done — one iteration, commit `feat(p2.8): refuse a prefix the TJ walk cannot attribute`.**
      RED confirmed before the change: with the check removed both shapes fell through to
      `not-one-array`, i.e. nothing refused the unattributed prefix. Mutation-verified afterwards
      by gating the check behind `false &&`: `scripts/mutate.sh` reported **CAUGHT** (exit 0), and
      restoring it returned the suite to green.
      **Both halves of the ruling are one property of the run set, not two.** No operator can
      appear inside a `TJ` array (its elements are strings and numbers only), so a "mid-array
      `Td`" is not expressible; its reachable form is a **second array on the same baseline,
      started by its own `Td`**. And a preceding `Tj` leaves no trace in the reported origin,
      because `TextMatrixWalk::step` is a no-op for a show operator. Both reduce to *every
      same-baseline run must come from the target's own `op_index`*, which is the check.
      Recorded as **R10.4** in the design doc, with the ruling's own wording left unchanged
      because it describes the property and not the constructible shape.
      **A `--test NAME` argument is not a filter.** `scripts/mutate.sh --test
      a_kern_that_spans…` exits 3 (`MEASUREMENT_ERROR`, no summary line) because `--test` names
      an integration target and the test is in the lib. The harness did its job — it refused to
      read "no summary line" as "no failure" — and the correct invocation is `--lib NAME`.

- [x] **R-2a The R8b fixture.** `two-mcid-one-baseline.pdf`: page content with two `BDC`/`EMC`
      units on one baseline, the edit target in the second, a run from the first lying further
      left. Operators: `BDC` `/P` `/MCID 0`, `Tm 72 700`, `Tj` a short run, `EMC`; then `BDC`
      `/P` `/MCID 1`, `Tm 200 700` (same `y`), `TJ` of two strings, `EMC`. Both units are `/P` so
      the scopes differ by `Block`, not merely by `Untyped`. Expected ink before any edit: unit-0
      run at `x=72`, target at `x=200`, tail at `200 + advance(target)`.
      Acceptance test first: `the_r8b_fixture_has_two_units_on_one_baseline`.
      **NEW ASSERTION:** none about reflow yet. The fixture's own guard asserts, **on the parsed
      operator list rather than on bytes**, that two `BDC`/`EMC` pairs exist, that their `/MCID`
      values differ, and that the two runs' baselines are equal. A byte-level assertion would
      pass on a stream that is textually right and semantically wrong.
      **Done — commit `feat(p2.8): commit the two-MCID one-baseline fixture (R8b)`.** The
      measured document is `HI` at `(72, 700)` in `Untyped`-free scope, and `AB`/`CD` at
      `(200, 700)`/`(232.016, 700)`; all three resolve to `MergeScope::Block`, because the
      builder writes a real `/StructTreeRoot` → `/ParentTree` → per-page array of two `/P`
      elements. **The structure tree is load-bearing, not decoration**: without it both units
      fall back to `MergeScope::Untyped(Some(mcid))`, which is a *finer* boundary and would let
      R-2b pass on the conservative reading while the coarse one — the one the doc names — was
      never exercised. The guard asserts `Block` explicitly for that reason.
      Mutation: changing both `/P` elements to `/Span` (an inline role) fails the `Block`
      assertion; restoring them passes. Deleting the fixture file fails the guard's own load.
      Two other mutations were tried and discarded as non-mutations: giving both `BDC`s the same
      `/MCID` fails the scope assertion, and the kern-less `[(AB) (CD)]` array was chosen over
      `[(AB) -250 (CD)]` so a later `Tz` bug (T-8) cannot move the tail's expected ink.

- [x] **R-2b Refuse a line whose runs leave its merge scope (R8b).** §7.3 was **ruled on
      2026-10-31**, so this is code. `reflow_tj_array` took `line_origin` as the minimum
      `origin.0` over every run on the baseline, and `on_baseline` filters on `baseline()`
      (`origin.1 + rise`) alone, with **no scope term**. A same-baseline run in another `MCID`,
      further left, makes `line_origin` too small and the `Td` offset correspondingly too large.
      **Depends on R-2a** for its fixture.
      Acceptance test first: `a_same_baseline_run_in_another_mcid_does_not_dislocate_the_tail`.
      **NEW ASSERTION:** that the edit refuses with `R8b-scope-left-of-line` rather than computing
      a wrong `line_origin`.
      **Done.** `ReflowRefusal::R8bScopeLeftOfLine` (`R8b-scope-left-of-line`); `line_origin` and
      `line_right` both come from `in_scope` (same-baseline runs with the target's
      `merge_scope()`), and a run outside it lying left of the line start refuses.
      Two things were found rather than assumed, and both are recorded in design §R8b.2:
      (1) **R8b had to move before R10b or it is dead code.** R10b refuses *any* same-baseline run
      at a different `op_index`, and no constructible two-unit line can avoid one (a `BDC`/`EMC`
      pair is an operator pair; a `TJ` array's elements are strings and numbers only, so one array
      cannot hold two scopes — the invariant `one_tj_array_cannot_carry_two_tagged_units` asserts).
      Measured: with the check after R10b the fixture refused `R10b-unattributed-kern`.
      (2) **R10b then had to be scoped to `in_scope`**, or R8b's `line_right` exclusion is dead
      code in the other direction: a right-hand neighbour would be refused as unattributable.
      The new `a_run_outside_the_scope_does_not_set_the_line_extent` is what makes that half
      observable, and it is written against the committed fixture **plus one injected run**
      because a wholly synthetic pair never reaches R4 — an empty document fails at the content
      read first, so the synthetic version of the test was mutation-SURVIVED.
      Both refusal arms and the extent exclusion were mutation-verified in the guarded file
      (`scripts/mutate.sh --lib`): each mutant caught, each restore green.
- [x] **R-2c Pin R5's user-visible string, and give R5 a real-content fixture.** **New work
      discovered 2026-10-31 while ruling §7.3, not a rename of anything.** Two gaps, named:
      **(i) the message is unasserted** — no test states the string a user reads for R5;
      `ReflowRefusal::message()` is pinned nowhere, and
      `a_line_that_crosses_content_levels_refuses_under_r5` asserts only `name()`, the internal
      identifier. The same gap now exists for R8b's message, which R-2b's tests also leave
      unasserted — R-2c's `message` guard should cover every variant, not just R5.
      **(ii) R5 has never fired on real content** — `xobject-single.pdf`'s page draws only
      `/X1 Do`, so no committed fixture puts page text and form text on one baseline; the gate is
      proven synthetically only, against a run pair built in the test.
      Both are defects in a gate **this phase relies on** rather than deferred inventory, which
      is why they stay in P2.8.
      Acceptance test first: `r5_reports_its_own_message_and_refuses_real_content`.
      **NEW ASSERTION:** that the R5 message is the exact sentence, and that a committed
      `page-and-form-one-line.pdf` (page text at a baseline, plus a form drawing text at the same
      baseline, page text starting left) refuses with `R5-straddles-levels` through `locate_runs`
      rather than through synthesized runs. R-2a's fixture cannot serve: it differs in
      `merge_scope`, while R5 fires on `xobject_path` — different term, different refusal.
      **Done 2026-11-01.** `page-and-form-one-line.pdf` committed (page `PAGE` at x=72, form
      `FORM` at x=200, both on baseline 700) and generated by `page_and_form_one_line()` in
      `testpdf.rs`. `every_reflow_refusal_names_itself_and_its_remedy` pins all seven variants,
      reading the variant list from the module's own `enum` body so an eighth refusal cannot
      arrive unpinned, and `the_variant_reader_sees_its_own_source_and_not_a_neighbouring_enum`
      feeds that reader a crafted sample including the defect shape. Counts 513/603 -> 516/606,
      ignored unchanged at 90, so no CI `#[ignore]` pin moved.

- [x] **R-H1 Assert the fixture tree holds no untracked files.** **New work discovered
      2026-11-01.** `750f5fb` committed 36 test-generated copies because `git add -A` swept them
      in, and nothing noticed for two commits: the concurrency tests create them with
      `std::fs::copy` beside a real fixture, they are byte-identical to an input, and their
      cleanup is `let _ = std::fs::remove_file(...)` on success paths only, so a panicking run
      leaves them and the suite still reports green. `.gitignore` covers two known prefixes, which
      is a backstop for two names, not a guarantee. No test enumerates `tests/fixtures/`; the
      `read_dir` calls in `ci_workflow.rs`, `docs_citations.rs` and `font_bundle.rs` walk `src/`,
      `docs/` and the font directory respectively.
      Acceptance test first: `the_fixture_tree_holds_no_untracked_files`.
      **NEW ASSERTION:** that every regular file under `tests/fixtures/` is reported by
      `git ls-files --error-unmatch`, and that the enumeration saw at least the committed fixture
      count, so an empty or unreadable directory cannot pass vacuously.
      **Form — a Rust test in `src-tauri/tests/`, not a shell step.** The suite already shells out
      to `git` (`the_font_payload_is_not_gitignored` runs `git check-ignore`, `release_version.rs` runs
      `git tag`), so there is a precedent and no new dependency. A gate step would be the wrong
      place: the gate asserts counts and build health, while this is a property of the working
      tree that must fail the same way locally, in CI, and in any editor's test run. Keeping it in
      the suite also means it is subject to the same mutation discipline as every other guard.
      **Dirty-tree behaviour — the deliberate part.** The test must ignore *modified* tracked
      files and flag only *untracked* ones (`git ls-files --others --exclude-standard`), because
      mid-iteration a legitimately edited tracked file is normal and must not fail the gate. The
      hazard is specifically a file that git does not know about, which is what a stray copy is.
      Stating it the other way round would make the test fire on every iteration.
      **Mutation that proves it:** copy `tests/fixtures/kerned-line.pdf` to
      `tests/fixtures/kerned-line-stray.pdf` while *not* matching either gitignored prefix, run
      the test, confirm it fails naming that path, then delete it and confirm green. A second
      mutation renames the stray to `sample-99.pdf`, confirms the gitignore backstop hides it, and
      records that the test is not a substitute for staging by explicit path.
      **Landed 2026-11-01 (iteration 21)** once `429540b` cleared the version-invariant red
      (**R-H3**, resolved by moving the carriers to 0.9.1). The test is
      `src-tauri/tests/fixture_tree.rs` -- `the_fixture_tree_holds_no_untracked_files` plus
      `the_untracked_reader_splits_on_nul_and_not_on_newlines`. Rewritten, not re-applied:
      iteration 20's copy was never committed and no copy survived (see `67c9655`).
      Mutation evidence, and the one place the harness could not certify it: **an untracked
      file is not a `git diff`**, so `scripts/mutate.sh` cannot see this mutant at all. Its
      freshness witness demands the mutated path be modified relative to `HEAD`, and the two
      ways to satisfy that both destroy the defect -- `git add -N` makes the stray *tracked*
      (measured: the guard then reports nothing and the harness reports `SURVIVED`), and editing
      a tracked neighbour leaves the stray itself undiffed. The catch was therefore measured
      with a direct `cargo test` pair instead: with `kerned-line-stray.pdf` present the guard
      failed naming that exact path; removing it passed. Counts 516/606 -> **518/608**, ignored
      unchanged at 90.

- [x] **R-H3 The carriers are stale now that `v0.9.0` is tagged — RESOLVED by a version bump.** **Discovered
      2026-11-01 (iteration 20), pre-existing and unrelated to that iteration's task.**
      `the_tree_version_is_ahead_of_every_published_tag` (`src-tauri/tests/release_version.rs:178`)
      **fails at `94d2d34` on a clean worktree**, so the local gate has been red since `v0.9.0`
      was created on `6caaedd` at 04:26 today. It is not a defect in the guard: the guard is
      doing exactly what `05a257f` built it for. The tree carries 30 commits past `v0.9.0`, all
      six carriers still say **0.9.0**, and HEAD is not the tagged commit, so `0.9.0 > 0.9.0` is
      false. Measured, both shapes, `--no-fail-fast`: plain **515 passed / 90 ignored / 1
      failed**, `--include-ignored` **605 passed / 0 ignored / 1 failed** — exactly the pinned
      516/90 and 606/0 minus the one guard.
      **Why this is `[!]` and not a fix.** Every available number is spoken for or forbidden:
      **1.0.0** is P2.8's and may not land before a confirmed installer (Q7, R-7, and this
      loop's standing instruction); **0.9.0** is taken by the tag; **0.9.1** is a *development*
      version, not a phase's, and taking it decides the cadence question **A-6**
      (`docs/P2.7-REVIEW-OPEN-QUESTIONS.md:29`), which is marked **Open** while Q7 rules only
      the per-phase mapping. It would also need a `## 0.9.1` section in
      `docs/RELEASE-NOTES.md`, and that section must carry the "rust 1.90 minimum" and "rust
      1.91 verified" lines `the_release_notes_name_the_toolchain_the_build_was_verified_on`
      demands — i.e. it would state that a build nobody has run was verified, which is the
      class of claim this whole guard set exists to stop.
      **What the ruling has to decide:** whether an in-flight phase carries a patch bump
      (`0.9.1`, with a release-notes section written as *unverified*), whether the carriers
      hold the last released number until the phase's own bump (`0.9.0`, which requires
      relaxing the guard for an untagged tree between a tag and the next phase bump), or
      something else. Do not answer it here.
      **Scope check, done rather than assumed:** CI is **not** red. `ci.yml` uses bare
      `actions/checkout@v4`, which fetches no tags; reproduced in a shallow clone of this repo,
      `git tag --list` returned **0** and the guard's `git tag --list v*` finds nothing and
      skips. The failure is local-only, which is why it went unnoticed — the tag was created at
      04:26:26, commit `324c131` landed 14 seconds before it, and the two commits after it
      (`03e231d`, `94d2d34`) are docs-only — and why the local gate and CI now disagree in the
      direction that matters (local red, CI green).
      **Resolved 2026-11-01 in `429540b`** (the ruling taken was: an in-flight phase carries a
      patch bump). All six carriers moved to **0.9.1**, with a `## 0.9.1` release-notes section
      that says in its own words that it is a development version, that no build was hand-run
      and none published. It names `rust 1.90` (the MSRV) and `rust 1.91.0` (the toolchain the
      local gate ran) in the adjacent-line shape
      `the_release_notes_name_the_toolchain_the_build_was_verified_on` parses. A `-dev` suffix
      was measured and is not available: `parse_semver` splits on `.` and requires three plain
      numbers. The guard is green again and **unchanged** -- the tree moved, not the invariant.
      Cadence question **A-6** stays Open for the next phase, but it no longer blocks the loop.

- [x] **R-G1 Assert the gate's command list against `ci.yml`.** **New work discovered
      2026-11-01.** `scripts/ralph/gate.sh` and `.github/workflows/ci.yml` are two hand-kept
      lists of the same checks. They have already drifted twice: fmt was in CI and absent from
      the gate until `144f65c` (so `714f2a9` passed the gate and failed CI), and clippy ran
      without `-D warnings` in the gate until this commit, which is the same failure in a
      smaller size — a warning passes locally and fails CI. Nothing detects the next drift.
      Acceptance test first: `the_gate_runs_the_checks_ci_requires`.
      **NEW ASSERTION:** that every `run:` command under `ci.yml`'s `rust` and `frontend` jobs
      appears in `gate.sh`, matched on the command text after collapsing whitespace, and that
      the set is non-empty so a parse failure cannot pass vacuously.
      **Is that comparison meaningful?** Not as a literal string match, for three measured
      reasons. (i) The two jobs run on different platforms with different setups — CI needs
      `apt-get install libwebkit2gtk-4.1-dev …` before anything compiles; the gate runs on a
      machine where those are already installed, and replicating the install would be wrong,
      not missing. (ii) Some CI steps have no local analogue at all: `cargo check --target
      x86_64-pc-windows-msvc`, `scripts/fetch-pdfium.ps1`, and the three PDFium-on-Windows
      tests cannot run on this aarch64 box, and `--include-ignored` here uses a different
      library that CI is explicitly told never to fetch. (iii) CI's `Tests` step is a shell
      script with count floors embedded, not a command the gate could contain; the gate
      expresses the same intent as two pinned shapes.
      **What is worth asserting instead, weaker but real:** a *declared* correspondence rather
      than a discovered one. Each check the gate does not run is listed in `gate.sh` with the
      reason it is out of scope (platform, or fetched binary), and the test asserts that every
      `ci.yml` `run:` line is either present in `gate.sh` or named in that exemption list. A
      new CI step then fails the test until someone decides which it is, which is the property
      that matters: the drift becomes a decision instead of an omission. The parse is over
      `ci.yml`'s step names and `run:` bodies only — asserting anything about *behaviour*
      equivalence between the two is not possible from text.
      **Not to be fixed here:** `npm ci` and `npm run build` stay missing from the gate. They
      belong to the frontend install/build path and are out of scope for this phase; this task
      records them as exemptions when it lands, it does not add them.
      **Landed.** `src-tauri/tests/gate_parity.rs` (`the_gate_runs_the_checks_ci_requires`, plus
      `the_parity_check_reports_what_it_is_given` for the parser) over a `>>> ci-exemptions` block
      in `gate.sh` holding 10 entries. Every `run:` body in all three jobs is parsed; the
      `windows-check` job's steps were kept rather than excluded, because they are the ones with
      no local analogue and are exactly the entries an allow-list is for. Three assertions the
      plan did not ask for: an exemption naming a command that no longer exists in `ci.yml`
      fails (an excuse cannot outlive its step), an exemption whose `covers:` command is no
      longer run by the gate fails (deleting a check cannot hide behind an old excuse), and no
      exemption may be a prefix of another (an allow-list must name checks, not wildcards).
      `fmt` and `clippy -D warnings` are additionally pinned by name and forbidden from being
      exempted, so the two historical drifts cannot be re-blessed as decisions. The `executed`
      floor is the measured value (2), not headroom.

- [x] **R-3 The A10 fixture.** Landed 2026-11-01 (`reflow_line` in `testpdf.rs`).
      `reflow-line.pdf` and `reflow-line-near-edge.pdf`, guarded by
      `every_fixture_the_reflow_design_names_is_committed`, `the_reflow_fixture_carries_the_a10_topology`
      and `the_near_edge_variant_has_almost_no_room_left` in `tests/reflow_fixtures.rs`, plus
      `the_committed_reflow_fixtures_are_the_builders_own_bytes` for byte stability.
      Counts moved 520 -> 526 and 610 -> 616 (**measured, not incremented**) across all four
      pin carriers. Two departures from the task text, both deliberate: (a) the fixture table
      lives in its own `### 6.2` section rather than reusing the XObject doc's guard, because
      that guard parses a different document and would have needed a second path anyway; (b)
      the near-edge variant is a **second file**, not a second page, so R-5 can assert "the
      stream is byte-unchanged" of the whole file.
      Original text follows.

      `two_run_line()` cannot carry A10 `two_run_line()` cannot carry A10 (§6.2: no second line, no `TJ`
      seam, nothing near the content box). Add a builder beside `too_wide_page()` in
      `testpdf.rs`, wired into `make_p24_fixtures.rs` with one line.
      Acceptance test first: `every_fixture_the_design_doc_names_is_committed` — extend the §6.2
      list so the new fixture is named and must exist on disk.
      **NEW ASSERTION:** that the A10 fixture is committed and byte-stable, and that it carries
      two lines, a `TJ` seam and a near-edge variant. `kerned-line.pdf` / `kerned-line-tz.pdf`
      (`6809678`) are the *guard's* fixtures: two lines and a seam, **no near-edge variant and no
      replacement-width case**, so they are a different topology.
      **Partly exists — must be shown RED.** The committed-fixture guard exists (`X4`); the
      clause naming this fixture does not.

- [x] **R-4 Row A10's guard: the move itself.** Write the A10 assertions against R-3's fixture.
      Acceptance test first: `a_wider_replacement_moves_the_rest_of_the_line_and_nothing_else`.
      **NEW ASSERTION:** after a write of a *wider* replacement, every run on the edited line has
      moved by exactly the measured width of the replacement, every run on every other line has
      unmoved ink, **and** the edited run's extracted text equals the requested string.
      `a_hand_built_td_moves_line_one_and_leaves_line_two_alone` (`9471313`) is the closest and
      is **not** this: it moves a hand-built `Td` with **no replacement text**, so it asserts
      nothing about growth, nothing about the run's extracted text, and nothing about the
      measured-width relation. This is the entry the plan's A10 row is actually waiting on.
      **Partly exists — must be shown RED against `9471313`/`b260966`.**
      **Done 2026-11-01.** The guard edits `ALPHA ` to `ALPHAab ` on `reflow-line.pdf` and asserts
      four properties on PDFium's per-glyph ink: the head of the line did not move, the tail
      moved by exactly the measured growth, the other line did not move, and the edited run
      reads back as the requested string with its tail's `origin.0` equal to `moved_to` **and**
      to `line origin + new width + kern` (R10.3's three-way relation, asserted separately).
      The untouched-line half is stated twice — once in ink and once over every run's
      `page_origin` on the reloaded document — so a tail glyph that happened to land right
      cannot stand in for the whole line.
      **RED confirmed** by transplanting the test onto `b260966` in a throwaway worktree: it
      failed with `the write reports its tail at 184.056; the reader puts it at 186.936`, short
      by the 2.880 pt seam kern that R-1a later put into the prefix. Three mutations of the
      guarded file were each CAUGHT via `scripts/mutate.sh --lib` and each restored green:
      `old_width` for `new_width` in the tail offset, the replacement text not written, and the
      splice taking one operator too many.
      **The replacement avoids `B`/`E`/`T` on purpose** — widening into letters the tail already
      carries duplicates the tracked glyph and an ink oracle then reads the wrong one. Counts
      moved 91→92 ignored and 618→619 `--include-ignored`, plain `passed` unchanged at 527;
      **measured, not incremented**, across all four pin carriers.
      Row A10 stays `Missing`: R-5 is not written and Q9 needs a confirmed installer.

- [x] **R-5 Row A10's refusal case.** Same fixture, near-edge variant.
      Acceptance test first: `a_replacement_too_wide_for_the_content_box_refuses_and_writes_nothing`.
      **NEW ASSERTION:** the refusal goes through the content box's `fits-width` path (§4 R3) —
      not R4's caller-supplied `limit_x` — **and** the stream is byte-unchanged after the
      refusal. `a_replacement_past_the_limit_refuses_under_r4` (`b260966`) asserts R4 with a
      `limit_x` handed in by the caller, and never inspects the content stream afterwards, so it
      covers neither half of this.
      **Done 2026-11-01.** `reflow_line_within_content_box` resolves the box from the document
      (`content_box`: `/CropBox`, defaulting to `/MediaBox`, both through the `/Parent` chain,
      normalised — §3) and passes its right edge to `reflow_tj_array`, which keeps its
      caller-supplied limit for the gate tests. R4's refusal is translated to the `fits-width`
      gate, carrying the two widths the decision compared: R3 says the change is the message, not
      the gate, so the *needed* width is the growth and the *available* width is the line's own
      room. Measured on the near-edge fixture: 9.064 pt of room against a 38.688 pt growth, so a
      resolver that returned a wider box could not pass by rounding. Two further guards are on
      `content_box` itself — the four selection properties (`/CropBox` first, `/MediaBox` default,
      inheritance through the page tree for **both**, normalisation) and the two refusal shapes
      (no box anywhere; a box present but unreadable, which must error rather than fall through
      to the next attribute). Six mutations of `src-tauri/src/editor/reflow.rs` were each CAUGHT
      via `scripts/mutate.sh --lib` and each restored green; the `ci.yml` floor was mutated both
      ways and both were caught. Counts moved 527 -> 530 plain and 619 -> 622
      `--include-ignored`, ignored unchanged at 92 — **measured, not incremented**, across all
      four pin carriers. Row A10 stays `Missing`: R-6 has no caller, R-7 needs a confirmed
      installer (Q9).

- [x] **R-6 Give `reflow_tj_array` a caller in the edit path.** Landed 2026-11-02 (`fec52e8`).
      Today it is reachable only from
      tests — §5.3 accepts that the *guard* has no caller, but the reflow itself must be wired
      before A10 can pass on a real document.
      Acceptance test first: `a_reflow_edit_reaches_the_document_and_its_inverse_restores_it`,
      written red against the old API (it failed on `fits-width` refusing at 145.4 against 85.4),
      and green after the wiring.
      **NEW ASSERTION:** the reflow write goes through the same path a user edit takes (so the
      edited copy, not the original, is what changes — D-2), and its inverse restores the exact
      pre-edit bytes. No existing test invokes `reflow_tj_array` outside its own module.

      **Ruling A applied**, not a sibling type: `ContentOperation` grew
      `ops: Option<OpVector>`, so a byte edit is the degenerate one-element case. Both sides of
      the vector travel **encoded** because `lopdf`'s `Operation` and `Object` have no `serde`
      impl in 0.45.0 — a fact this row discovered by compiling the wrong assumption.
      `revert()` refuses (not no-ops) when the recorded `new_stream` is no longer at `op_index`.

      **One defect of my own, caught by an existing test:** `try_reflow` did not require the
      selection to end a word, so editing `H` in `Hi` moved the `i` — a duplicated letter.
      `merged_width_refusal_quotes_both_widths` fails on that mutation, in the
      `--include-ignored` shape only. Fixed by `ends_a_word`.

      Gate pins `531/93 → 523/93`, `624/0 → 616/0`; the −8 is `undo.rs`'s 10 tests retired minus
      this row's 2. Retiring `undo.rs` also settles the ruling's "no sibling type" half.
      Four mutants, all CAUGHT; the staleness one **survived first**, which is why
      `a_vector_leg_refuses_when_its_operations_changed_since` exists.

- [x] **U-2 Replay `ReflowOperation`.** Landed 2026-11-02. U-1 acceptance (b).
      **The §7.4 ruling resolved itself into ruling A**: the persisted record and the inverse are
      the *same* leg (`ContentOperation.ops`), not a sibling. `ReflowOperation` stays what it
      is — an in-memory description of the write, no `serde` impl, and its own doc says undo is
      not wired — and `OpVector` is the persistable form of the same three operations. That is
      why no new mechanism was needed: R-6's vector leg already replayed.
      Acceptance test: `a_reflow_shaped_multi_operand_edit_is_one_undo`. It asserts the write
      inserted a `Td`; that the inverse is **one** leg covering **3** operations rather than one
      entry per operator; that the leg survives a `serde_json` round trip (the claim "persisted"
      depends on); and that one undo restores the exact pre-reflow stream in one splice.
      `undo_restores_the_do_and_drops_the_clone` covers a *different* grouped write (`Do` +
      clone, operator count unchanged) and was not treated as evidence.
      Mutants, both CAUGHT: the splice restoring nothing, and `ops` marked `skip_serializing`.
      The second is the load-bearing one — the in-memory path stays green under it, so only the
      round-trip assertion can see a leg that never reaches the UI.

- [x] **R-7 Row A10 `Missing → Have`, and the 1.0.0 bump.** Landed 2026-11-02 (tag `v1.0.0` at
      `1e6bfd8`; docs commit `e64c805` carries the flip). Last, and only after a confirmed
      installer (Q9). Bumping to 1.0.0 before that was forbidden by Q7's intent even though Q7
      assigns P2.8 to 1.0.0, because a version string names a build a human has run.

      **The acceptance test was written, and it was not a formality.** It did not exist when this
      row was reached — `grep` found the name only in this plan. Written as
      `the_parity_matrix_promotes_a10_only_with_a_recorded_installer` in
      `src-tauri/tests/release_version.rs`. It asserts that a promoted A10 row names the
      dispatch, the artefact id and the tag, and that the dispatch id also appears in
      `docs/RELEASE-NOTES.md`, so the row and the release record cannot drift apart. Two
      mutants, both CAUGHT and both restored: stripping the dispatch id from a promoted row
      ("A10 is promoted to `Have`, but its row does not name 41461007177"), and removing the id
      from the notes while the row kept it ("the hand-test provenance would exist only in the
      matrix cell that depends on it"). The second is the one that matters: without it a
      reviewer sees a row citing a build nobody wrote down, which is unfalsifiable from the tree.

      **What the guard cannot do, stated so it is not mistaken for more.** It cannot know whether
      a human ran the installer; that evidence is on the user's machine. It refuses the *shape*
      where a row is promoted with no provenance written down, which is the failure that
      survives review.

      **Order actually executed**, matching the 0.9.0 provenance rule: notes section before the
      bump (2026-11-02, `afadcc4`), build-only dispatch `41461007177` at `1e6bfd8`, hand-confirm
      on 2026-11-02, tag at `1e6bfd8` — the commit the artifact was built from, not the docs-only
      `e64c805` that was HEAD at confirm time. That staleness delta is recorded **in the tag
      message**, not elided.

      **The count moved with it.** `525/93 · 618/0`, up one in both shapes for the new guard;
      the ignored pin is still 93, which is the check that this was not a PDFium test changing
      shape. Four carriers updated: `gate.sh`, `ci.yml` (floor and comment), `ci_workflow.rs`
      (assertion and message), `PROMPT.md`. The `RELEASE-NOTES.md` counts table was **not**
      changed: it documents the shipped 1.0.0 build, measured before this test existed, and
      rewriting it would falsify the record of what was hand-tested.

      **1.0.1 is reserved, and the reservation is not a claim.** The tree moved to 1.0.1 in the
      same turn because `the_tree_version_is_ahead_of_every_published_tag` went red the moment
      `v1.0.0` existed — observed, not predicted. 1.0.1 is reserved for the R5 rename to
      "docu PRO" (`docs/DECISIONS.md` §9 item 5, scheduled as 1.0.1 in `docs/P3-PLAN.md`). No
      P3 feature lands under it.

      **Filed from the hand-test, not a P2.8 defect:** overflow UX. The `fits-width` refusal
      quoted both widths correctly when the box had no room; the user's assessment was that the
      behaviour is right and the *presentation* is the future row. Nothing in P2.8 waits on it.

- [x] **T-8 Reader's kern term omitted `Tz`.** Landed 2026-11-01. `tj_fragment_origins`
computes the kern as `pen_x -= number / 1000.0 * state.size` with no
`horizontal_scale / 100` factor, while `spaced_width` applies that factor to advance and
spacing. So on any page at `Tz != 100` every run after a kern is misplaced. Found while
ruling R10 and **deliberately not fixed there** (`docs/P2.8-reflow-DESIGN.md` R10.1).
Measured, not argued, on `kerned-line-tz.pdf` at `Tz 50` through `locate_runs`: the reader
puts `CD` at x=**94.008** where PDFium drew it at x=**91.008** — off by **3.000 pt**,
which is `250/1000 x 24 x 0.5`. At `Tz 100` the two agree, which is why the suite is green.
Acceptance test first: the T-8 assertion below, which does not exist yet.
**NEW ASSERTION:** that `locate_runs` on `kerned-line-tz.pdf` reports the second `TJ`
fragment within 0.05 pt of its PDFium glyph origin. **No existing test compares the reader
to the ink at a non-100 `Tz`.** `a_kerned_lines_glyphs_are_where_iso_9_4_3_puts_them_at_tz_50`
looks like it does and does not: it never calls `tj_fragment_origins`, it compares a
hand-computed expectation against PDFium's grid. Verified by mutation — replacing the kern
term with `pen_x -= 0.0` leaves **both** kerned-line tests green at `Tz 50` and `Tz 100`,
so neither can observe the reader (`R10.2` of the design doc). The fixture, the constants
and the expectation all exist; only the comparison against the reader is missing.
The assertion is RED today by construction: the measured gap is 3.000 pt against a 0.05 pt
tolerance, 60x it. Fix is one factor in one expression. **Blocks nothing in H4**: R-1..R-7
are reflow-side, and a reflow that moved a kern-positioned tail would inherit this error
(3 pt at `Tz 50`, 0 at `Tz 100`) — which is the reason to land T-8 **before R-4 starts
asserting positions**, not before R-1..R-3.

      **Done.** The reader now reads `pen_x -= number / 1000.0 * state.size *
      state.horizontal_scale / 100.0`, and two guards hold it:
      `the_reader_puts_a_kerned_tail_where_pdfium_drew_it_at_tz_50` (the acceptance test, red
      before at the measured 94.008 against PDFium's 91.008) and
      `the_kern_term_carries_the_horizontal_scale` (a hand-built text state, so the property is
      also covered by the plain suite — the PDFium one is `#[ignore]`d and absent from Linux CI).
      Both were mutation-verified with the factor removed, and both fail. Counts moved
      526 -> 527 and 616 -> 618, ignored 90 -> 91, **measured across all four carriers**.
      Two facts measured while landing this, both recorded rather than fixed here:
      (a) the reflow's own kern term (`reflow.rs`, `kern_after_target`) also omits the factor and
      its comment says so — it is now a *separate* defect, filed as **T-8b** below, because
      fixing it changes `moved_to` for `Tz != 100` pages and no R-4 guard exists yet to hold it;
      (b) at `Tz 50` the reflow still reports `moved_to = 136.704` for `ABab`, which is correct
      only because `shift` compares two quantities that carry the same unscaled kern.

- [x] **T-8b Reflow's kern term omits `Tz` too.** Landed 2026-11-02. The omission was wider than
      the task text: `kern_after_target` *and* the replacement measurement were both unscaled.
      Measuring `AB -> ABab` unscaled and then placing it in the reader's scaled text space left
      the reported tail at **136.704** where the ink draws **104.352** — 32.352 pt, of which
      29.352 is the width factor and 3.000 the kern factor. Fixing only the kern term, as the
      task named, would have left 29.352 pt uncorrected and the acceptance test red.
      `RawRun` gained `horizontal_scale` (the `Tz` factor, populated from the walk); `reflow`
      multiplies both its measured widths and its kern term by it, so the two sides of the module
      cannot disagree about where a kerned tail starts.
      Acceptance test: `a_reflows_reported_tail_origin_matches_the_ink_at_tz_50`, which compares
      `moved_to` against PDFium's `C` origin and asserts the `Tz 100` reading differs first. It is
      `#[ignore]`d, so `the_reflows_tail_position_carries_the_horizontal_scale` states the same
      property over code paths with no library, which is what keeps it in the Linux job.
      Mutation-verified three times, mutant in `reflow.rs` each time: dropping the scale from the
      width, from the kern term, and the same against the `#[ignore]`d sibling — all CAUGHT, all
      restored green. Counts 530 -> **531** and 622 -> **624** (ignored 92 -> **93**), measured
      across all four pin carriers. The `ci.yml` ignored pin was mutated both ways to 92 and 94
      and the `passed` floor to 530; each failed the Linux guard, restored green.
      Original text follows.

      `reflow_tj_array` computes `kern_after_target` as `number / 1000.0 * run.font_size` with no
      `horizontal_scale / 100` factor, and its own comment records the omission ("Everything here
      is unscaled text space: `Tz` does not enter"). That was true only while the reader shared
      the assumption; the reader is now scaled, so on a `Tz != 100` page `moved_to` is off by
      `n/1000 x Tf x (1 - Tz/100)` — 3 pt at `Tz 50`.
      Measured, not argued: `reflow_tj_array` on `kerned-line-tz.pdf` with `AB -> ABab` reports
      `moved_to = 136.704`, the `Tz 100` answer, on a page at `Tz 50`.
      **NEW ASSERTION:** that `moved_to`, not merely `shift`, is the quantity compared to ink.
      `a_kerned_prefix_includes_the_kern` compares `moved_to` to a *hand-computed* expectation
      and would go on agreeing with itself. Not blocking R-4, which is at `Tz 100`.

- [x] **R-H2 Add `cargo fmt --check` to the gate.** **Landed 2026-11-02 (`144f65c`, with
      `7022633` updating the header it invalidated and `1183b45` adding the parity guard).** The
      row as first written is kept below, because it names the drift it was filed for and that
      drift was real; the citation is corrected here.

      **What was actually built, cited by symbol rather than by description:**
      - `scripts/ralph/gate.sh` runs `cargo fmt --check` in `src-tauri` alongside both
        `cargo test` shapes, clippy with `-D warnings`, `tsc` and `vitest`. Its header comment
        records the two drifts by commit, so a later reader does not have to re-derive why fmt
        is not optional: it was in CI and absent from the gate until `144f65c`, and clippy ran
        without `-D warnings` until `dfb8549`.
      - `src-tauri/tests/gate_parity.rs :: the_gate_runs_the_checks_ci_requires` is the
        acceptance test. It compares the `run:` bodies in `ci.yml` against the commands in the
        gate and fails on a check present in one and absent from the other, with an explicit
        `ci-exemptions` block for steps that cannot run locally. Two checks are additionally
        pinned by name, so the comparison cannot be satisfied by excusing them: `cargo fmt
        --check` and `cargo clippy --all-targets -- -D warnings`. The row asked for the
        allow-list to be "non-empty-and-claimed rather than a wildcard", which is what that
        pin does, and for the comparison to be by command rather than step name, which is what
        `command_body` implements.
      - The floor comment in that test reads **measured at 2**, and the assertion is `executed
        >= 2`; lowering it is the drift, not a clean tree.
      - `the_parity_check_reports_what_it_is_given` guards the comparator itself, so a matcher
        that finds nothing cannot make the parity test pass by reading an empty set as
        agreement.

      **Corrected name:** this row named the test `the_gate_runs_every_check_ci_runs`. No such
      test exists; the real name is `the_gate_runs_the_checks_ci_requires`. Recorded rather
      than silently fixed, because a plan row citing a test that does not exist is the same
      defect class the citation guards exist to catch — and it is exactly what happened here.

      **Why the row was written in the first place, kept verbatim:** after R-2a landed, the
      committed tree at `f01c792` was not `cargo fmt`-clean (`cargo fmt --check` named two `Tm`
      operator vectors in `testpdf.rs`), and nothing in the loop reported it. R-2b's own run
      formatted them as a side effect, which is how the drift was found rather than avoided. A
      gate that is a strict subset of CI's is a gate that can report green on a tree CI rejects.

## H4b. R5 rename housekeeping → 1.0.1 — task list

Design: `docs/P3-rename-housekeeping-DESIGN.md` (frozen, approved 2026-11-03). Decisions
D-R1..D-R9, ruling R5 in `docs/DECISIONS.md` §9 item 5.

- [x] **R5 Product name and bundle identifier → DocuPro, with the library migration.**
      Landed `330a4ad` ("P3 R5: rename to DocuPro in one commit, with the library migration it
      requires"). `productName` and `identifier` changed together, because the identifier *is*
      the Windows upgrade identity and the data-directory name; changing it is what forces the
      migration, so shipping one without the other would move the name and lose the library.
      **The migration is copy-never-move** (D-R4/D-R5): `migrate_legacy_data_dir` copies
      `com.documentreader.app/library.db` into `com.docupro.app` before `Db::open`, skips when
      the destination already holds a database (so a second launch cannot overwrite a library
      the user has since edited), and leaves the old file in place so the operation is
      idempotent, crash-safe and reversible by hand.
      **Hand-tested 2026-11-03 by the user on the dispatched installer — HAND TEST PASSED:**
      name checks, Add/Remove double entry, migration notice, library survival. That is rule 1
      satisfied for this row: the gate alone does not close a phase, a human on the installer
      does.
      **Evidence:**
      - dispatch `41651299040` (workflow_dispatch, build-only) at `330a4ad`
      - artifact `13237103980`, `document-reader-windows-installer`
      - installer `DocuPro_1.0.1_x64-setup.exe`, 10,359,989 bytes,
        sha256 `b7cbe7eb…decab03d`
      - tag `v1.0.1` at `330a4ad` — the commit the artifact was built from, per the
        0.9.0 provenance rule. The eight P3.1 commits on top of it are the recorded staleness
        delta, in the tag message.
      **Guards:** `the_product_name_is_stated_once_and_agrees_everywhere`
      (`src-tauri/tests/product_name.rs`) reads `productName` and asserts the window title,
      `index.html` `<title>`, the Toolbar label and the README heading all carry that exact
      string, and that `identifier` is reverse-DNS — mutation: change one site to `Docu PRO`
      and it fails naming that site. `a_moved_database_is_copied_before_it_is_opened`
      (`src-tauri/src/editor/migrate.rs`) runs against two temp dirs so it never touches a real
      profile — mutation: delete the copy call and it fails with the empty-library symptom
      (D-R4), not a compile error.
      **Accepted consequence, hand-observed rather than assumed** (DECISIONS §9.5): the
      identifier change makes an existing hand-test install a *different* application to the
      installer, so both entries appear in Add/Remove until the old one is removed. Deliberate
      now while the install base is hand-test machines only; costly later.
      **Not renamed:** repository, git remote, crate (`document-reader`) and npm name stay
      (D-R7/N6) — R5 names the *product*, and none of those is read at runtime to build a path
      or a title.

## H5. P3.1 annotations breadth → 1.1.0 — task list

Design: `docs/P3.1-annotations-DESIGN.md` (frozen, approved 2026-11-03). Decisions D-A1..D-A10.
A row is `[x]` only when its gate is green **and** the type is in the palette the user can
actually reach — a dictionary builder with no tool is not a shipped type (Q9 in spirit: an
untested thing must not be built upon).

**The standing rule for every row below, and the reason row 1 wrote refusals rather than
catch-alls:** a kind whose builder does not exist yet must refuse loudly. `annotation_dictionary`
returns `Err`, the appearance and flattening matches skip it. Silent substitution — drawing a
line as a box, a squiggle as a straight line — is the failure mode this phase is most exposed to,
because every type shares one blob and one writer.

**Rows are ordered by proven capability, not by the palette's visual order.** The highlight
family first: `/QuadPoints` + `/F` handling is already proven by the shipped four. Then the note
family. Then drawing, where D-A8 forces appearance-stream work.

- [x] **A-1 AnnotationKind to 13 types, `shape` retired as a name.** Landed `d74af2f`, fixed
      `66334d3`. `FreeText(FreeTextMode)` covers textbox/callout/typewriter; `Line { arrow }`
      covers line/arrow; `Rect`/`Oval`. `parse` aliases stored `shape` rows to `rect` on read —
      no DB migration, and `Rect::as_str()` never writes `shape` again.
      **Guards:** `every_annotation_kind_round_trips_through_its_stored_name`,
      `the_retired_shape_name_reads_as_rect` (mutant: alias removed → FAILED),
      `an_arrow_is_not_a_plain_line`. Frontend side: `styleKeysFor` falls `rect` back to the
      persisted `annotation.style.shape` key (mutant: alias removed → FAILED), because renaming
      the *tool* would otherwise silently revert a colour the user had picked.
      **Refusals in place:** `annotation_dictionary` → `Err`; appearance + flattening → skip.

- [x] **A-2 Squiggly: the fourth markup type.** Landed `927c89d`, pins corrected `a7a189c`.
      `/Subtype /Squiggly` with the same `/QuadPoints` geometry as underline. The row's value was
      a data-loss bug it exposed: `flatten_annotations` counted squiggly as drawn, emitted no
      operations for it, then deleted it — so "flatten on save" destroyed every squiggly. The
      `drawn` push is now gated on the pass actually being able to draw the row.
      **Guards:** `flattening_does_not_count_a_squiggly_as_drawn` (mutant: count it → FAILED);
      frontend `oscillates above and below its centre line` (mutant: straight line → FAILED — a
      bar and a wave share a bounding box, so only the point list distinguishes them).
- [x] *A-2 original wording, kept for the record:* `/Subtype /Squiggly`, same `/QuadPoints` geometry
      as underline, same `/F 4`. `annotation_dictionary` already emits the subtype (A-1 added the
      arm); what is missing is the blob's `HighlightBlob` acceptance, the palette entry, and the
      flattening decision.
      **The refusal to keep:** `export`'s flattening pass must NOT draw squiggly — it can only
      render a straight line, which is a different mark. Leave it to viewer synthesis from
      `/QuadPoints` (D-A8: markup needs no `/AP`). A-1 already skips it; this row must not
      "improve" that.
      **NEW ASSERTION:** a squiggly round-trips through save→reopen with subtype `Squiggly` and
      the same `QuadPoints` as an underline over the same rects, and the flattened appearance
      stream contains **no** stroke for it.

- [x] **A-3 The note family: textbox, callout, typewriter (D-A4/D-A8).** Landed `479d1b4`,
      pins `7615a1d`, CI `41670506900` green with no skipped step. `annotate/appearance.rs` builds
      the `/AP /N` stream: wrapped lines, `/BBox` the user's box, standard-14 Helvetica in its own
      `/Resources`. `/IT` is written only where it is not the default (typewriter
      `/FreeTextTypewriter`; a text box gets no key; a callout is free text with a leader line,
      not its own IT value). `/CL` is written for callout only. Two refusals: empty free text and
      a callout with no target — both would otherwise save a mark that is not what the user drew.
      **`/DR` was the subtle part:** `/DA`'s font name is resolved against the *annotation's* own
      `/DR`, not the page and not the appearance's `/Resources` (ISO 32000-1 12.7.3.3), so
      `annotation_dictionary` now writes both from one constant. Without it an editor reopening
      the annotation falls back to a default font and re-lays-out the text at the wrong width.
      `annotation_dictionary` gained a `&mut Document` because an appearance stream is a new
      object; D-A5/D-A6 will need the same shape.
      **Guards:** `a_textbox_writes_freetext_with_an_appearance_and_no_it_key` (mutants: `/AP /N`
      → null FAILED, `/DR` dropped FAILED), `a_typewriter_writes_the_typewriter_it_key` (mutant:
      `/IT` on a text box FAILED), `only_a_callout_writes_a_leader_line` (mutant: corner anchor
      FAILED), `a_callout_without_a_target_is_refused`, `a_free_text_annotation_with_no_text_is_refused`
      (mutant: refusal removed FAILED), `flattening_does_not_count_free_text_as_drawn` (mutant:
      appearance claimed FAILED — A-2's data-loss trap in a new kind), palette reachability tests
      (mutants: typewriter entry removed FAILED, unfinished Oval offered FAILED).
- [x] *A-3 original wording, kept for the record:* Three `FreeTextMode`s
      sharing `FreeText(FreeTextMode)`. Dictionary subtypes `/FreeText` for all three; the mode
      picks `/IT` (`/FreeTextTypewriter` for typewriter) and whether a leader line (`/CL`) is
      written for callout.
      **D-A8 applies:** these need `/AP`, because no viewer synthesises free text from a rect.
      `/DA` must name a font from the bundled set, or the text is invisible in other viewers —
      this is the row where `appearance.rs` starts.
      **NEW ASSERTION:** saved file's dictionary carries `/Subtype /FreeText`, `/IT` for the
      typewriter, `/CL` only for callout, and a non-empty `/AP /N` stream.

- [x] **A-4 Ink `/AP` (D-A8).** Landed `3a36f34`, pins in the same commit, CI `41833314510`
      green. `appearance::ink_appearance` writes `/AP /N`: one `m`/`l` path per stroke with `S`
      (stroke, not fill), width `INK_STROKE_WIDTH = 2.0`, round caps and joins, `/BBox` from the
      stroke bounds with every point translated from page space into the box's own space.
      `/InkList` records where the pen went, not what the stroke looks like -- width, caps and
      joins live only in an appearance -- so before this row an ink mark saved, reopened and was
      invisible everywhere except Acrobat. `ink_annotation_dictionary` gained `&mut Document`
      for the same reason `annotation_dictionary` did in A-3.
      **Flattening still refuses ink, structurally:** it is skipped *before* the drawn-guard,
      because the pass has no stroke-path primitive and moving it past the guard would delete
      every stroke while the row looked drawable -- A-2's bug in a new kind.
      **Guards:** `an_ink_annotation_writes_an_appearance_stream` (mutant: `/AP` dropped
      FAILED), `the_ink_appearance_draws_the_stroke_path_not_a_bounding_box` (mutant: `S`→`f`
      FAILED), `the_ink_appearance_box_matches_the_annotation_rect` (mutant: `/BBox` widened
      FAILED), `flattening_keeps_ink_as_an_annotation_rather_than_deleting_it` (mutant: count as
      drawn FAILED).
      **Mutation notes worth keeping:** two mutants initially survived *mis-aimed* -- `S`→`f`
      hit free text's frame and `/BBox` hit free text's box, because both builders share those
      strings; both were re-aimed by line number. A third survived for a real reason: the test
      asserted the substring `"40"`, which a page-space y of `640` also matches, so it passed on
      exactly the bug it existed to catch. The assertion now parses operator lines.

- [x] **A-5 Line and arrow (D-A3: lopdf-only, pdfium cannot author these).** Landed `89e1a1f`,
      pins in the same commit, CI `41836449605` green. `/Subtype /Line` with `/L` (the two
      endpoints) and an `/AP /N` that strokes the diagonal in box space; arrow adds
      `/LE [/None /OpenArrow]` and a filled head drawn into the appearance. `/Rect` is derived
      from the endpoints rather than supplied, because the spec requires it to enclose the line
      and a rect that merely approximates them clips the stroke and misplaces hit-testing.
      `/LE` is written only for an arrow: a plain line's endings are the spec default, and
      writing a default reads as a decision the writer made.
      **`OpenArrow`, not `Arrow`:** `/LE`'s values are a closed set in Table 179 and `Arrow` is
      not a member, so a viewer would silently fall back to a plain line.
      **The head is drawn *and* declared.** `/LE` is what a viewer that renders lines itself
      reads; `/AP` is what a viewer that only blits appearances shows. One alone leaves half the
      viewers with the wrong mark.
      **Guards:** `a_line_writes_its_two_endpoints_and_an_appearance` (mutant: `/L` dropped
      FAILED), `an_arrow_writes_an_arrowhead_in_le_and_a_plain_line_writes_none` (mutant: `/LE`
      never written FAILED), `the_line_appearance_strokes_the_diagonal_not_a_box`,
      `the_arrow_appearance_draws_a_head_the_plain_line_does_not` (mutant: head branch disabled
      FAILED), `a_line_with_coincident_endpoints_is_refused`, palette reachability (mutants:
      Line removed FAILED, Oval offered early FAILED).
      **Honest limit:** removing Line from flatten's structural skip changes no test, because
      `appearance_for` returns `None` for line today and the drawn-guard would exclude it anyway.
      The skip is kept as defence in depth with a comment saying so; it is *not* claimed as
      verified protection.
      Frontend: line/arrow take their endpoints from the drag's start and release, not from a
      bounding box -- a diagonal and its bbox are different marks.

- [x] **A-6 Oval (D-A3 lopdf-only).** Landed `3105e8f`, pins in the same commit. `/Subtype
      /Circle` with the curve inscribed in `/Rect`, which is preserved unmodified -- an inscribed
      oval must not rewrite the rect to its bounds, and the non-square case renders as an ellipse
      because that is what inscribing means (12.5.6.8). Appearance: four cubic Beziers at the
      standard kappa offset, the construction every producer uses, so our ellipse matches a
      viewer's own rendering of `/Circle`.
      **Guards:** `an_oval_writes_a_circle_subtype_inscribed_in_its_rect` (mutant: subtype
      `Circle`→`Oval` FAILED), `the_oval_appearance_draws_a_curve_not_the_bounding_box` (mutant:
      kappa→1.0 FAILED, **only after the test was strengthened**), `an_oval_in_a_dead_box_is_refused`.
      **The kappa mutant survived the first version of the test and that was a real gap:** the
      test checked the four quadrant points and the curve count, and four curves through the
      right quadrant points bulge differently while still landing on those points. The assertion
      now pins the first curve's operator line exactly
      (`200 77.61424 155.22849 100 100 100 c`). My first expected value was wrong -- I mixed the
      two radii -- and the emitted geometry was right; the expectation was corrected, not the
      code.
      **Palette test rewritten, not deleted:** it used to assert Oval was *absent*, which passes
      forever once Oval ships. It now checks the real invariant -- no offered tool lacks a
      writer.
      Frontend: oval joins `DRAG_TOOLS` and the rect-anchored blob branch. Both were needed:
      without the first the gesture is never captured, without the second it falls through to
      the markup arm and writes `rects`, which the shape writer cannot parse.

- [x] **A-7 Comment pane: list, sort, filter, statuses (D-A7).** Statuses accepted/rejected/
      completed/cancelled/none stored in the blob, `/State` written when set. Landed `1ef587a`,
      CI `41931156511` green.
      **Assertion 1 — round trip and `/State`:** `every_status_writes_its_own_state_name`,
      `a_status_writes_state_and_its_review_model`, `an_annotation_without_a_status_writes_no_state_keys`,
      `a_status_this_build_does_not_know_writes_nothing`. The last one is the one that matters
      most: an unknown status must write *nothing* rather than a plausible-looking `/State`,
      because a viewer that reads state names as a closed set would otherwise be handed a
      value it has to guess at.
      **Assertion 2 — exactly one undo entry:** `pushes exactly one entry for one status
      change` (`src/state/EditorProvider.test.tsx`), not in the Rust suite. It counts by
      *walking the stack*, not by counting `set_annotation_status` calls: two entries issue the
      same call, so a call count cannot see a duplicate. The second undo must reach the create
      and empty the table.
      **Where the pane's own behaviour is guarded:** `src/components/CommentPane.test.tsx` —
      sort/filter/status driven through the real `EditorProvider` and the real `invoke.ts`, with
      only the backend faked.
      **Honest limit:** the *statuses* half is the strong half. The pane is a stateless view
      (D-A11), so its sort/filter state has no persistence to test, and an assertion that
      "the list is still sorted after a refresh" would be asserting React, not our code.

- [x] **A-8 Reply chains (D-A5/D-A6).** Blob gains `parent`; a reply is a `note` with a parent.
      `/IRT` written on save. Delete-parent cascades. Landed `1ef587a`, CI `41931156511` green.
      **Assertion 1 — `/IRT` names the parent's `/NM`:** `a_reply_writes_irt_naming_its_parents_object`.
      Two guards exist beyond the assertion's letter because the ordering is what actually
      breaks in the wild: `a_reply_written_before_its_parent_still_finds_it` (a reply must not
      depend on its parent having been written first) and
      `a_reply_whose_parent_is_gone_is_detached_not_dropped` (a missing parent detaches the
      reply rather than deleting it — dropping the user's text to satisfy a pointer is the
      wrong failure).
      **Assertion 2 — deleting the parent removes the reply:** `deleting_a_reply_leaves_its_parent_alone`
      covers the direction that is safe to get wrong only once, and the cascade itself is the
      schema's (`annotations_are_cascaded_when_the_document_is_deleted`, `bookmark_cascade_delete_is_enforced`).
      **Assertion 3 — the reply's text is in the FTS index:** `a_replys_text_is_searchable`.
      Also `a_reply_to_a_reply_is_found_by_replies_to` (chains nest) and
      `a_corrupt_status_is_absent_rather_than_an_error` (a bad blob reads as untriaged).
      **Honest limit:** "delete-parent cascades" is enforced at the *document* level by
      `ON DELETE CASCADE`; a reply's removal when only its parent row goes is not separately
      asserted, because the parent's own delete goes through the annotation delete path that
      `deleting_a_reply_leaves_its_parent_alone` exercises in the other direction. If a
      parent-only cascade is later relied on, it needs its own guard.

- [x] **A-9 XFDF import/export (D-A9/D-A10).** Landed `1ef78d3`, CI `41931156511` green;
      save-dialog follow-up `d5404b8` (below).
      **Assertion 1 — export → import into a copy → equality:**
      `export_then_parse_round_trips_the_fields_that_matter` and
      `a_quad_round_trips_back_into_per_line_rects`. The second is the one that would have
      been missed: a highlight exported as one union rect re-imports as a single box, so the
      per-line rects the writer produced are checked back value-by-value, not by rect count.
      **Assertion 2 — a second import adds zero rows and reports its skip count:**
      `merge_of_an_exported_file_imports_nothing_the_second_time`, plus
      `merge_skips_an_existing_name_and_counts_it` for the mixed case (one existing name, one
      new) where "skip" and "import" must both happen and the count must be 1, not 0 or 2.
      **D-A10 was not implemented until this row.** `skipped_existing` existed on the report
      struct and was never incremented, so a repeat import would have written duplicate rows
      while reporting a clean run. Found by writing the assertion rather than by reading the
      code. The skip is keyed on the annotation **name**, which for our own exports is the row
      id.
      **Four further bugs fell out of the same assertions, all invisible to a "did it compile"
      check:** quick-xml delivers an entity as its own event, so treating text nodes as the
      whole value dropped `&amp;`-style content from every note; trimming text nodes then ate
      the spaces either side of an entity; XFDF's `State` values were compared against the
      blob's lowercase spelling, so any status from a real file was silently dropped; and
      `line` geometry was read from the file but never written to it.
      **Import decides first and writes second.** `merge` returns what would be inserted,
      then one transaction (`db::annotations::add_many`) inserts all of it. A fifty-row file
      that failed on row forty would otherwise leave thirty-nine rows and a report describing
      a document the user does not have.
      **Save-dialog follow-up, `d5404b8`:** export wrote through a Blob and an anchor click.
      In a desktop webview that has no destination the user chose, and it was the source of
      the jsdom `Not implemented: navigation` line in every gate run. It now asks the save
      dialog and writes the chosen path through `save_xfdf`; a cancelled save writes nothing
      and claims nothing, guarded by `writes nothing and claims nothing when the save dialog
      is cancelled` (mutant: the cancellation check removed — caught).
      **Mutation coverage:** M26–M40, fifteen mutants across the merge/parse/serialize path,
      all caught — each re-run until the substitution was confirmed present, because a
      mutant that never applied reports SURVIVED on unchanged code.

- [x] **A-10 Search resolves a hit in each text-bearing type (D-A12).** Landed `4e36346`,
      CI `41939678096` green (Frontend, Rust, Windows — all success).
      **NEW ASSERTION:** a query matching a textbox/callout/typewriter/reply body returns that
      annotation's page and id.
      **Assertion 1 — a hit in every text-bearing kind:**
      `every_text_bearing_kind_produces_a_hit_that_resolves_to_its_page_and_id` inserts a note,
      textbox, callout, typewriter and a commented highlight, then asserts for each that the
      hit exists, is tagged `Annotation`, carries the row's page, carries an id, and has a
      snippet containing the needled term. The kind list is written out rather than looped over
      `as_str()`: the point is that the text-bearing set is *enumerated*, so a new kind arrives
      as a decision here instead of silently joining a loop.
      **Assertion 2 — a reply:** `a_reply_is_indexed_and_resolves_to_its_parents_page` (D-A12's
      "a reply is indexed with its parent's document/page").
      **Assertion 3 — the UI end:** `SearchPane.test.tsx` — an annotation hit passes its id to
      the callback, a document hit passes `null`; `App.select.test.ts` — the id becomes a
      nonce-bearing select request, and a document hit *clears* the previous selection;
      `EditorProvider.test.tsx` — the request selects the row, works twice for the same id,
      and survives a document change in the same render.
      **Two defects the assertion found, both of which looked finished from the outside:**
      `snippet(AnnotationSearch, 2, …)` addressed column 2, which is `page` — `content` is
      column 3 there because that table carries an extra `annotation_id` ahead of the two
      columns `Search` has. Every annotation hit was therefore displaying its page number as
      its snippet. And the pane dropped `annotationId` entirely: the click called
      `onOpenHit(entry, hit.page)`, so a hit inside a note jumped to the right page and
      selected nothing — half of D-A12, and invisible because the page was correct.
      So the row was not the "shared code path, so it must work" formality recorded on
      2026-11-04. That reading was wrong in the same way A-9's was.
      **Mutation coverage:** M41–M45, five mutants, all caught, each re-run until the
      substitution was confirmed present — snippet column 3→2; `hit.annotationId`→`null`;
      the selection effect gutted; the selection effect moved *before* the document reset
      (caught by the cross-document test only); a document hit keeping the previous selection.
- [x] **A-11 Free-text note box hides its own text (post-1.1.0 defect, A-3 family).** Landed
      `d05b7db` + `e49dc8b`, CI `42325390987` on `e49dc8b`. Reported by the user hand-testing
      the 1.1.0 installer: *"text written in the note box is misaligned so that it gets hidden"*.
      **Four independent causes, and the fourth is why the first three were invisible.** Each was
      measured (`real Chrome CSS at zoom 0.5/1/2/3` + PDFium raster of the saved file), not
      reasoned about, because the three stream-level guards from A-3 all passed while the box
      rendered its text off the page.
      1. **Zoom-blind preview.** The overlay drew at a fixed `12px`; the writer draws `12pt × zoom`
         (0.5x–2x mismatch measured: DOM glyph 12px against PDF 6/12/24/36px, inset 4px vs 1px at
         0.5). Preview and file agreed only at scale 1, so a box looked like it fitted text the
         file would overflow. Preview now derives font size, leading and inset from the writer's
         own constants, and `App.css` no longer sets them — a stylesheet that can silently
         disagree with `appearance.rs` is the bug's delivery mechanism.
      2. **Typed newlines collapsed.** `wrap_to_width` split the whole string on whitespace, so
         `\n` became a space: three typed lines came back as two re-flowed ones. `/Contents` kept
         the newlines, so the pane and the page disagreed about the line count. Now splits on
         newlines first, keeps interior blank lines as rows, drops one trailing break.
      3. **Box under one line drew nothing.** `baseline_from_top` started at the full font size, so
         the truncation check fired on line 1 and the stream was `BT`/`ET` with no `Tj` — a legal,
         invisible appearance. Now `FREE_TEXT_SIZE.min(height)`.
      4. **No `/Rect` = `/AP /BBox` guard existed for free text** (the ink pair had one). Added;
         pins position as well as size so a flipped rect cannot pass.
      **Guards — all four mutation-verified, each substitution confirmed present before the run:**
      `a_short_free_text_box_still_shows_its_text` (clamp removed → *"a 10pt free-text box rendered
      with no ink at all"*), `typed_line_breaks_start_the_text_where_the_user_put_it` (split
      reverted → *"expected 3 ink bands, found 1"*), `the_text_stays_inside_its_own_box` (shared
      width decoupled → dies), `FreeTextPreview.test.tsx` (inline metrics reverted → 3 of 4 fail).
      **The render assertion is the whole point.** A-3's guards read the stream, and a stream that
      draws nothing is legal PDF; nothing between A-3 and A-11 ever rasterised a saved file.
      `tests/free_text_appearance.rs` renders real bytes through PDFium and counts ink. Two traps
      it cost to find, both recorded because they would have produced a green pass wearing a
      label: a bordered textbox's own frame satisfies "something was drawn" from the wrong cause
      (ink-only claims use borderless `FreeTextMode::Typewriter`), and three parallel tests writing
      one `page.pdf` rendered each other's bytes — two reds that looked exactly like product bugs.
      Before/after raster: `docs/evidence/free-text-before-after.png` (zoom 2, box + 20pt margin;
      top row three typed lines collapsing to one, bottom row a 10pt box rendering nothing).
      Generated by the same harness the tests assert on, not drawn over.
      **Pins re-measured, not incremented:** plain `611/93 → 617/96`, include-ignored `704 → 713`.
      The Linux `passed` floor had drifted to **525 against a measured 616** — it could have lost
      91 tests without failing; raised to 617. Four numbers across `gate.sh`, `ci.yml` and the two
      `ci_workflow` guards move together; all four edits hit the guards, which is those guards
      working. Reverting the two stream fixes reproduces the user's exact symptoms; restoring them
      makes all three pass.

- [x] **A-11b Editor chrome: note-prompt textarea first line flush against the border
      (post-1.1.0 defect, A-11 family).** Landed with the A-11 follow-up; reported by the user
      hand-testing the fix build itself, which is the useful part — A-11 shipped and still looked
      wrong in the one place the pixel tests cannot see. *"the typed text renders flush against /
      overlapping the top border, first line half-clipped."*
      **Scope held by evidence, not assumption:** `free_text_appearance.rs` rasterises the saved
      file and counts ink, so the file was already correct. This is editor chrome only — the
      *editing* textarea, which shares no rule with the free-text mark. The writer was not touched.
      **Cause, measured in real Chromium rather than reasoned from the CSS:** `.page-stage` sets
      `line-height: 0` so it can shrink-wrap the page raster. The textareas said `font: inherit`,
      which is a *shorthand* — it re-applies the inherited line-height along with the family and
      size. Measured on the live element: `lineHeight "0px"` against `fontSize 14px`. Each line box
      was zero pixels tall, so every line drew at the same y overprinting itself, and the first
      line hung above the content box where the border clipped it. A named `line-height` is what
      overrides a shorthand; `padding` supplied the inset the control had never had (UA default
      2px, and nothing on this rule). Fixed at `line-height: 1.4; padding: 3px 4px` — UI chrome, so
      fixed pixels, not the writer's points-times-zoom. `.kind-free-text` untouched.
      **Why the isolated harness lied first:** a standalone page with the same `App.css` reported
      `lineHeight "normal"` and 2px padding — no defect. The defect only exists inside
      `.page-stage`, so the harness had to reproduce the real ancestor chain before it could
      observe anything. A reproduction that cannot fail is not a reproduction.
      **Guards — `tests/app_css_chrome.rs`, all four mutation-verified:**
      `the_textarea_rule_covers_the_note_editor_too` (editor selector dropped → dies),
      `the_textarea_sets_a_line_height_that_overrides_the_inherited_zero` (`line-height` removed →
      dies; also rejects `normal` and ratios under 1), `the_textarea_carries_a_top_inset`
      (`padding: 0` → dies; range-checked 2–8px), and
      `the_free_text_preview_keeps_its_metrics_out_of_the_stylesheet` (preview `font-size`/
      `line-height` re-added → dies), which guards A-11's own fix from being undone by the next
      person who wants to "just centre the text". These are Rust, not Vitest: jsdom has no layout
      engine and Vitest stubs CSS imports to an empty string, so a frontend guard here would have
      asserted nothing while reporting green — rule 5's exact failure mode.
      Before/after, real Chromium: `docs/evidence/note-prompt-before-after.png`.
      **Pins re-measured, not incremented:** plain `617/96 → 621/96`, include-ignored `713 → 717`
      (`--include-ignored` reported 717). Four numbers across `gate.sh`, `ci.yml` and
      `ci_workflow.rs` moved together and each edit was caught by the guard that watches it.

**Not scheduled:** polygon/cloud (D-A1 names them; they need the same lopdf path as line and can
follow without a new ruling).

---

## Loop hygiene (do every iteration)

- [ ] Update `LOOP_LOG.md` with the iteration record.
- [ ] Remove any probe/example file created for investigation.
- [ ] `git status` must show only the intended files before committing.

---

## P3.6 — the UX shell, from the P3.6a design

**Rulings:** all six sign-off questions in `docs/P3.6a-UX-ARCHITECTURE-DESIGN.md` §6 were
**accepted by the operator on 2026-12-13**, verbatim: *"All recommendations accepted."* Those
answers are binding on this section the same way §F rulings bind P2.7:

- **Q1 accepted** — add a minimal Home surface (recent documents + a tool entry point; no
  promotion, no cloud).
- **Q2 accepted** — build the tab strip as part of this shell work; P3.6 fills it.
- **Q2a accepted** — **a navigation surface and the panel it opened have independent
  lifetimes.** Closing the surface that led to a tool must not dismiss the tool.
- **Q3 accepted** — add "Recognize text" to the **selection menu**, while **keeping** automatic
  indexing at import.
- **Q4 accepted** — adopt **pinned vs one-shot** tools.
- **Q5 accepted** — Compress keeps its **dialog** (the §5.1 disclosure obligation); panels are
  for tools that configure repeatedly.
- **Q6 accepted** — promise **nothing** from the `docs/P3-PLAN.md` §2 ledger.

**Order matters and is deliberate.** The shell comes first because the design's central claim is
that DocuPro's defect is structural: a panel-stack has no *place* for a tool, which is how
`CompressDialog` and `OrganizePanel` shipped imported-by-nothing in 1.5.0. Building view modes on
top of the old stack would rebuild them on the stack.

**Definition of done for the whole section:** every feature in the All-tools catalogue is
reachable in a **mounted** application, asserted by a test (design §10.7). Reachability is not
"the component exists"; it is "a user can click it".

---

### S1 — the shell: tab strip with independent lifetimes

- [x] **S1.1** A tab strip with **one fixed tab** (Home, icon-only, no close control) and
      **closable tabs** for `All tools` and for each open document.
      Acceptance: opening two documents yields three closable-ish tabs plus the fixed Home;
      closing `All tools` leaves it absent from the strip. A test mounts the real app, opens two
      documents, asserts the tab count and that Home has no close affordance.
      **Mutation:** give Home a close control → the test dies.
      **Landed 2026-12-13.** `src/components/TabStrip.tsx` (the strip), `AllToolsSurface.tsx` (an
      honest empty destination; its catalogue is S4.1), and `App.tsx` state: `openDocuments`
      (a set, so re-selecting a document focuses its tab rather than adding a second), `active`
      (which surface is shown), `allToolsOpen` (closable independently of `active`). Tests:
      `src/App.tabs.test.tsx`, four cases against the mounted app --- one fixed Home tab with no
      button inside it, one closable tab per open document, the `All tools` tab absent after its
      close, click-to-switch, and a close scoped to one document. **Mutations, both in the guarded
      component and both a pair:** giving Home a `closeLabel`/`onClose` makes
      `shows a fixed Home tab…` fail on `within(home).queryByRole("button")` (CAUGHT); making
      `closeAllToolsTab` a no-op makes `removes the All tools tab…` fail (CAUGHT). The Home
      *surface* (S1.4) is deliberately not claimed here --- the strip renders a labelled stub.

- [x] **S1.2** **The independent-lifetime rule (Q2a).** Closing the `All tools` tab must leave
      the document's tool panel mounted.
      Acceptance: with the All-tools panel open beside a document, close the `All tools` tab;
      the panel is still present and still functional. Test asserts the panel survives.
      **Mutation:** couple panel dismissal to tab closure → the test dies. This is the ruling;
      the test is what makes it a rule rather than a sentence.
      **Landed 2026-12-13.** `AllToolsPanel.tsx` (a sibling of `.content`, not a child of the tab)
      and `App.tsx` state: `toolsPanelOpen` is its own boolean, written only by the tab's
      `openToolsPanel` and the panel's own close control — **never** by `closeAllToolsTab`. The
      `All tools` tab is no longer an `ActiveTab` destination; selecting it opens the panel, and
      its selected state is `toolsPanelOpen`. Tests: `src/App.tools-panel.test.tsx`, three cases
      on the mounted app — the panel opens beside the document (not instead of it); it survives
      `Close All tools tab`; and closing the panel itself leaves the tab and document in place
      (independence runs both ways). **Mutations, both in `App.tsx` (the file the test reads),
      both a red/green pair:** `closeAllToolsTab` also calling `setToolsPanelOpen(false)` fails
      `keeps the panel when the All tools tab is closed` (CAUGHT); the panel's `onClose` also
      calling `setAllToolsOpen(false)` fails `closes the panel without closing the tab…` (CAUGHT).
      The catalogue itself is still S4.1 — the panel renders the honest empty `AllToolsSurface`.

- [x] **S1.3** Active vs inactive tab styling, and a **favourite toggle inside the document
      tab** (design §2, measured in shot 08).
      **Landed 2026-12-13.** Two cues on `.tab.active` (a raised background and a heavier weight)
      versus the grey `.tab`, pinned by a stylesheet guard that asserts the *difference* rather
      than two absolutes. The star lives in `TabStrip.tsx`'s `Tab`, rendered only when a document
      supplies a `favourite` prop -- so Home and the catalogue tab carry none. The set of ids is
      owned by `App` (`favourites`) and persisted under `tabs.favourites`; the read-back is gated
      by `favouritesReady` so the empty default cannot overwrite a stored set. The helpers live in
      `src/state/favourites.ts` and are total on corrupt input. Tests: `src/state/favourites.test.ts`
      (helpers) and `src/App.favourites.test.tsx` (five mounted cases), plus two guards in
      `tests/app_css_chrome.rs`. **Mutations, five, each a red/green pair:** removing the star's
      `cursor` (CSS guard, CAUGHT), making active's background equal the base (CSS guard, CAUGHT),
      giving Home a star (CAUGHT), dropping `stopPropagation` (CAUGHT), and sharing one favourite
      across tabs (CAUGHT twice).

- [x] **S1.4** A minimal **Home** surface (Q1): recent documents and a tool entry point. No
      promotion, no cloud, no sign-in affordances. An honest empty state: *"No documents yet.
      Open a PDF to begin."*
      **Landed 2026-12-13.** `src/components/HomeSurface.tsx` (the surface plus a pure
      `recentDocuments` helper that sorts by `lastOpenedAt ?? addedAt` descending — the same
      order the backend's `list` uses — and caps the shortlist). The tool entry point is an
      `All tools` button that opens the S1.2 panel; the recent list opens a document through the
      same `handleSelect` the library sidebar uses, so a Home row is a real open and not a
      second, divergent path. Tests: `src/App.home.test.tsx`, five mounted cases — the empty
      state exact sentence, newest-first order (with a never-opened document falling back to its
      `addedAt`), a row opening the document (viewer heading + selected tab), the tool button
      opening the panel, and the absence of any promotion/cloud/sign-in affordance. **The
      sidebar gained `aria-label="Library"`** because Home now lists document titles the sidebar
      also shows; the existing App/forget/tabs/favourites/tools-panel tests scope their row
      clicks to `within(library())` so a title is no longer ambiguous. **Mutations, five, each a
      red/green pair in `HomeSurface.tsx`:** forcing the empty state over a full library
      (CAUGHT), reversing the sort (CAUGHT), a no-op tool button (CAUGHT), a no-op row click
      (CAUGHT), and adding a `Sign in` link (CAUGHT). No Rust test changed, so the counts did not
      move.

### S2 — the three-level tool container

- [x] **S2.1** An **icon rail** where each icon is a **mode**, and a **variant dropdown** per
      icon (design §4.1). Start with the tools we ship, not a speculative set.
      Acceptance: the comment icon offers its variants with a tick on the current one; selecting
      a variant changes what a click on the page does. Test asserts the dropdown exists, that the
      tick follows selection, and that the page-mode actually switched (by asserting the mode
      state, not by reading source text).
      **Landed 2026-12-13.** `src/components/ToolRail.tsx` -- a narrow column of modes rendered
      inside a `.viewer-with-rail` row beside the viewer (so the rail resizes the page rather than
      scrolling away with it). Three modes are the shipped set: Comment (highlight/underline/
      strike/squiggly), Text (note/textbox/callout/typewriter), Draw (ink/line/arrow/box/oval),
      plus Select and Redact. `RAIL_MODES` is exported and **total over `AnnotationKind`**: a kind
      with no rail entry fails a completeness test rather than vanishing from the mode surface.
      Each mode has a variant dropdown (`role=menu` of `menuitemradio`s) with a tick on the active
      one. Choosing a variant clears redaction and sets the tool; Redact clears the tool. Tests:
      `src/components/ToolRail.test.tsx`, four cases -- the Comment variants with the tick
      following the choice, a drag that writes `underline` after the rail selects it (the drawing
      test proves the *page mode* switched, not just an attribute), exclusivity (Redact takes the
      page from Comment), and completeness over `AnnotationKind`. **Mutations, four, each a
      red/green pair in `ToolRail.tsx` (the file the test reads):** dropping `setActiveTool(kind)`
      (3 fail), Redact no longer clearing the tool (exclusivity fails), `aria-checked={false}`
      (tick test fails), removing the `squiggly` variant (2 fail). Two more, in `App.css` (the file
      the Rust guard reads): active background set equal to inactive (CAUGHT), rail `flex-shrink:
      0` -> `1` (CAUGHT). Each restored and re-run green; `cmp`/`diff` confirmed each landed.
      Counts: +2 Rust in both shapes (the two `app_css_chrome.rs` guards), +4 vitest.

- [x] **S2.2** **Pinned vs one-shot** (Q4). A pinned tool stays active for repeated use; an
      unpinned tool fires once and reverts.
      Acceptance: with a tool unpinned, placing one annotation reverts to select; pinned, two
      consecutive placements both use it.
      **Mutation:** ignore the pinned flag → the test dies.
      **Landed 2026-12-13.** `EditorProvider` gains `toolPinned` (default `true` — the behaviour
      the palette always had) and `consumeTool()`, which clears `activeTool` only when unpinned.
      `create()` now resolves to `boolean` so a refused/failed write is not read as a placement.
      `AnnotationOverlay` calls `consumeTool()` after every write path (ink, line/arrow, sweep,
      free text, callout, note) **only when `create` returned true**. `ToolRail` carries one pin
      toggle (`aria-label="Keep tool active"`, `aria-pressed`) appended after Redact — one flag for
      the rail, not per-kind, because Q4 asks for the behaviour rather than a per-tool setting.
      Tests: `src/components/ToolRail.pinned.test.tsx`, four cases — unpinned reverts after one
      placement and a second drag writes nothing; pinned writes two rows of the same kind; a
      zero-size drag (nothing written) does not consume the tool; a **failed** write does not
      consume it either (the case that separates "consume on a drag" from "consume on a mark").
      **Mutations, five, each a red/green pair in the file the guard reads:** `consumeTool` never
      reverts (2 fail), always reverts ignoring the flag (1 fail), overlay consumes before the
      write succeeds (1 fail — only after the failed-write case was added; the zero-size case
      alone SURVIVED this mutant because it returns before `create`, a coverage hole the mutation
      exposed and the fourth test closed), `create` returns `true` on failure (1 fail), and the
      pin button cannot unpin (2 fail). Each restored and re-run green. No Rust test changed, so
      both Rust pins and the six count carriers are unchanged.

- [x] **S2.3** **The left panel configures; the rail changes the mode** (design §1). The panel
      must not be the mechanism by which a mode is chosen.
      Acceptance: switching mode via the rail updates the panel's contents; the panel contains
      no mode-switching control.
      *Landed 2026-12-13 (iteration 36).* `src/App.mode-panel.test.tsx` mounts `Root`, opens a
      document, drives the rail and reads the `Tool settings` region: the panel names
      `Comment — Highlight`, then `Draw — Ink` on a rail switch, and offers no control whose label
      is a mode or variant. The flat `TOOLS` palette is gone from `EditorPane`; the panel names
      the rail's choice via `selectionForTool` and configures only colour/opacity. Mutations run
      in the guarded files (`EditorPane.tsx`, `ToolRail.tsx`): a palette button inside the panel,
      a hardcoded label, and a rail that stops writing the active tool -- all CAUGHT. The new
      `App.css` guards (`the_settings_panel_names_the_mode_without_looking_like_a_mode_switch`
      plus its parser test) were mutation-verified against `App.css` itself; the first parser
      version missed a descendant selector (`.editor-tools button[...]`) and SURVIVED, which is
      why it now matches a class *token*. Two Rust tests added, so the six count carriers moved.

### S3 — three page behaviours

- [x] **S3.1** **Pane resizes** the page (design §2): an open pane narrows the page column and
      the page re-flows. The page is never covered.
      *Landed 2026-12-13 (iteration 37).* The document area is one flex row (`.document-view`
      holding `.page-column` and the pane), so the Comments pane is a **sibling of the page
      column** rather than a block below the viewer in the scrolling `.content` column.
      `src/App.document-view.test.tsx` mounts `Root` and asserts the sibling relationship and
      left-to-right order (3 cases); `an_open_pane_resizes_the_page_rather_than_landing_below_it`
      in `tests/app_css_chrome.rs` reads the mechanism from `App.css` (row is `flex`, page column
      is `flex: 1` with `min-width: 0`, pane is `flex-shrink: 0` with a `px` width). The pane also
      became closable (`Close Comments`) with a View-menu toggle, because design §5.4 names
      "panels that never close" as the anti-pattern. Mutations all in `App.css`/`App.tsx`:
      `flex-direction: column` on the row (CAUGHT), `flex: 0 1 auto` on the page column (CAUGHT),
      `flex-shrink: 1` on the pane (CAUGHT), pane never rendered (3 dies), pane nested inside the
      page column (2 dies), close button a no-op (1 dies). Two Rust tests added, so the six count
      carriers moved 1220/1347/1326, measured.

- [x] **S3.2** **Floating menu / toast overlays** the page, leaving layout untouched.
      The Fill & Sign refusal notice (previously a `<p class="form-notice">` below the raster) is
      now `.page-toast`, a `position: absolute` descendant of `.page-stage` with `pointer-events:
      none`, so it floats over the sheet and neither moves the raster nor adds a line to the column.
      Guarded in `src/App.page-toast.test.tsx` (mounted: containment + role + per-document clear)
      and `src-tauri/tests/app_css_chrome.rs` (`position: absolute` + `pointer-events: none`).
      Carriers moved 1221/1348/1327, measured. **Note:** the task wording names a "floating menu"
      as well; the menu is already an absolute overlay and was not touched — this task delivered the
      *toast* half against a real defect, not a new menu surface.
- [x] **S3.3** **Banner sits above** in the page column, shrinking the page area.
      *Landed 2026-12-13 (iteration 39).* The password-protected read-only notice
      (`.encrypted-banner`) was the first child of `.viewer-canvas`, the box that **scrolls** —
      "at the top of the page's scroll range", not "above the page area": on a zoomed page it
      scrolls out of view with the page it describes and takes a line of the scroll instead of
      shrinking the visible page. It is now a sibling of `.viewer-canvas`, above it in the `.viewer`
      column, with `flex-shrink: 0` while the canvas is `flex: 1`, so it keeps its height and the
      page gives up the difference. `src/App.page-banner.test.tsx` mounts `Root` and asserts the
      banner is not inside `.viewer-canvas`, is a sibling above it in the same column, and does not
      follow the user to a plain document (2 cases); `the_banner_sits_above_the_page_and_shrinks_it`
      in `tests/app_css_chrome.rs` reads the `flex-shrink: 0` / `flex: 1` pair from `App.css`.
      Mutations, all in the file each guard reads: banner back inside `.viewer-canvas` (mounted
      CAUGHT), `EncryptedBanner`'s `encrypted` guard dropped (case 2 CAUGHT), `.encrypted-banner`
      `flex-shrink: 0` removed (CAUGHT), `.viewer-canvas` `flex: 1` removed (CAUGHT). One Rust test
      added, so the six count carriers moved 1222/1349/1328, measured.

### S4 — the catalogue and reachability

- [x] **S4.1** An **All tools catalogue**, flat grid, **no gating badges** (design §3 — nothing
      is withheld in DocuPro). Search field above it.
      Acceptance: every shipped feature of design §9.1 appears in the catalogue.
      **Landed 2026-12-13.** `src/components/toolCatalogue.ts` is the data — one `CatalogueEntry`
      per §9.1 feature (`{id,label,hint,surface,needsDocument}`), so a missing feature is a missing
      **id** rather than a shrunken grid, and the `surface` field is the hook S4.2 will use to say
      *which* surface a card must produce. `AllToolsSurface.tsx` renders it as one flat `<ul>` (no
      group headings — that is the panel stack this shell replaces), with the search field above it
      (`filterCatalogue`, a view not a removal: an empty result says so, clearing restores all),
      and no lock/premium badge. Cards are destinations: choosing one closes the browser and
      reveals the document (`App.tsx`'s `chooseCatalogueTool`), and a document-scoped card is
      disabled with a stated reason when nothing is open while the library-wide Search card stays
      enabled. Tests: `src/App.all-tools.test.tsx` (6 cases on the mounted app) and
      `the_catalogue_is_a_flat_grid_under_a_search_field` in `app_css_chrome.rs` (the grid/search
      mechanism jsdom cannot lay out). **Mutations, all in the file each reads:** drop a catalogue
      entry (vitest CAUGHT), make `filterCatalogue` return all (`_query` ignored — CAUGHT), a
      `<h2>` inside the grid (CAUGHT), the search field moved below the grid (CAUGHT), `onChoose`
      a no-op (CAUGHT), a "🔒 Premium" badge (CAUGHT); `display: grid`→`block` and
      `display: block`→`inline` in `App.css` (CAUGHT). One Rust test added, so the six carriers
      moved 1222/1349/1328 → **1223/1350/1329**, measured.

- [x] **S4.2** **The reachability guard (design §10.7, and the P3.4 defect class).** A test that
      mounts the real application and asserts **every catalogue entry can be clicked and produces
      its surface**. A source-text assertion does not satisfy this: 1.5.0's
      `command_callers.rs` proved an invoke name exists while `CompressDialog` was imported by
      nothing.
      **Mutation:** remove any one mount → the guard must name the feature that became
      unreachable, not just fail.
      **Done** (`src/App.reachability.test.tsx`): one case per catalogue id, plus a coverage case
      that `Object.keys(SURFACES)` equals the catalogue ids and that each probe's `kind` equals the
      entry's declared `surface`. The guard found a real gap on first run: the `ocr` "Scan and
      recognise text" card declared a `panel` that nothing mounted (`index_document` was reachable
      only through the failure banner's Retry). Closed by `src/components/OcrPanel.tsx`, mounted in
      the document view, which keeps automatic-at-import recognition (P3.5 Q5) and adds a manual
      re-run. Mutations CAUGHT by name: removing `<OcrPanel>` → `'ocr'` fails; removing
      `<ProtectAction>` → `'protect'` fails. The selection-menu half of Q3 is still S5.1.

- [x] **S4.2b** **The reachability guard's click must be load-bearing, not decorative.** The
      guard S4.2 installed passed even with the **card click removed entirely** and with
      `chooseCatalogueTool` made a no-op. Both were measured (iteration 47): opening the document
      *before* the click mounts every panel/rail/viewer surface in the document view, so the
      click proved nothing for 11 of 12 cards, and only S4.1's single `compress` case caught the
      no-op. This is the "a guard that can pass vacuously is worse than no guard" failure the repo
      treats as cardinal: S4.2's whole claim is *"can a user click it and land on its surface"*.
      **Fixed:** the case now opens the document, returns **Home** (unmounting the document view),
      asserts as a *precondition* that `Editing tools` is gone, then clicks the card and asserts
      it comes back. **Mutation pair (in the guarded `App.tsx`, restored green after each):**
      no-op `chooseCatalogueTool` now fails **all 12 named cases** where the old guard passed
      silently; restoring it returns 13/13 green.

- [x] **S4.2c** **The dialog probes' trigger press must be load-bearing too.** S4.2b fixed the
      *card* click, but the same vacuity remained one surface-type over: for the three `dialog`
      cards (`protect`, `certificate`, `compress`) the case asserted only that the dialog is
      present *after* pressing its trigger, never that it was **absent before**. The guard's own
      docstring claimed *"a user does not see a dialog merely by being on the page"*, a property
      nothing asserted. **Measured (iteration 48):** mutating `ProtectAction`/`SignAction`/
      `CompressAction` to render their dialog **unconditionally** left the guard **13/13 green** —
      the trigger was decorative for all three. (The *no-op trigger* mutant was already caught, so
      the realistic wiring defect was covered; what survived is the "a dialog is always on screen"
      state a careless mount introduces, which the copy explicitly promises does not happen.)
      **Fixed:** each dialog probe gains a `query` (the same landmark, returning `null` not
      throwing); the case asserts `probe.query()` is `null` before the trigger press and present
      after. The coverage case now requires every triggered probe to carry a `query`, so the
      optional-chaining `probe.query?.() ?? null` cannot pass vacuously for a new dialog probe.
      **Mutation pair (always-render, in the three guarded components, restored green after each):**
      old guard 13/13 green; new guard fails `'protect'`, `'certificate'`, `'compress'` by name on
      `dialog must not be visible before its trigger is pressed`. Removing a `query` from one probe
      fails the coverage case (`dialog probe "compress" has a trigger but no query`). Count
      unchanged (body-only within an existing `it.each`), so the six carriers do not move.

### S5 — contextual entries

- [>] **S5.1** **"Recognize text" in the selection menu** (Q3), keeping automatic indexing.
      **MOVED to P3.8 by the 2026-12-14 ruling — not P3.6 work.**
      Acceptance: selecting text on an image-only page offers the action; invoking it runs
      recognition for the document; selecting text on a born-digital page does not offer it.
      **Mutation:** offer it unconditionally → the second assertion dies.

      **BLOCKED (2026-12-14, iteration 42) — the surface this task names does not exist, and
      building it reverses binding rulings.** The acceptance is premised on *selecting text on
      the page*. There is no text-selection surface:
      - the page renders as a raster `<img className="page-image">` (`src/components/ViewerPane.tsx`),
        with no DOM text laid over it; there is no `getSelection`, no selection/marquee overlay,
        no `onContextMenu`, and no `user-select: text` anywhere in `src/` on any branch (checked
        with `git grep` and `git log -S`). A scanned page has no text to select by construction.
      - Recognised text is stored **only in FTS5**, never written onto the page — ruled **Q2**
        (`docs/P3.5-OCR-DESIGN.md` D-C6) — and the released product states this to the user:
        *"you cannot select, copy, or highlight recognised text on the page in this release"*
        (`docs/RELEASE-NOTES.md`).
      - **No pixel→PDF coordinate mapping exists in 1.6.0** (ruled **Q6**, D-C10), which any
        selection overlay would need.
      - Per-**page** image-only state is not exposed to the frontend — only document-level counts
        (`IndexStatus.pagesImageOnly`, `src/api/types.ts`). So *"selecting text on an image-only
        page"* cannot be evaluated per page with today's API.
      - The one text-addressable surface (`TextRunOverlay`, via `get_page_text_runs`) exists only
        where a text layer exists — i.e. **born-digital**, the opposite of the case the
        acceptance targets. On a scan it is empty.

      **RULED 2026-12-14 (user): option (a) — schedule the selectable-text layer as its own
      phase.** S5.1 is therefore not implementable in P3.6 and is **moved out of this programme**
      into a new phase, **P3.8 — the selectable-text layer** (see the phase section added below).
      S5.2 follows it. Do **not** build a selection surface in P3.6, and do not reinterpret S5.1
      against a different surface here: the ruling names the phase, and the phase owns it.

      Original analysis, kept because it is the reason for the ruling (was: needs a ruling):
      (a) schedule the selectable-text layer + pixel→PDF mapping as its own phase (reversing
      Q2/Q6 for a later release), which makes S5.1 implementable; (b) redefine S5.1 against a
      surface that exists (e.g. the search empty-state or a page affordance) — a design change
      needing sign-off; or (c) drop it as an accepted refusal under C-8. **Do not fabricate a
      selection surface and a test that manufactures the very selection it claims to detect.**

- [>] **S5.2** The selection menu **anchors to the selection**, not the pointer (design §4.3),
      **MOVED to P3.8 with S5.1.**
      with icon actions in row 1 and labelled actions in row 2.
      **BLOCKED behind the same missing surface as S5.1** (iteration 42). A menu cannot "anchor
      to the selection" where no selection exists; this resolves with S5.1's ruling.

### S6 — comments: two entry points, one list

- [x] **S6.1** A compose box at the top of the Comments pane for a **comment on the current page**,
      alongside the existing page-anchored popup. Both land in the same list.
      Acceptance: a pane-composed comment and a page-anchored comment both appear in the list;
      the pane-composed one carries **no page-jump control** and no click-on-page origin, records
      the page it was written on (the model is page-required by P2-D4/D-A2, see the ruling below),
      and **survives save + reopen**.
      **Mutation:** write the pane comment to an in-memory list → the save-and-reopen case dies.

      **DONE (2026-12-14, iteration 45).** Implemented under the ruling's option (b), no migration:
      `EditorProvider.composeComment(text)` writes a real `note` (`v:1`, fixed `point`, `paneComposed`)
      through the same `add_annotation` command the page popup uses, pushes an undo entry (redo
      re-creates with a fresh id), and the pane lists it with a plain `pN` label instead of a jump
      button. Tests: `CommentPane.test.tsx` (4) assert one list, page recorded, save+reopen survival,
      and the empty-comment refusal; `EditorProvider.test.tsx` (3) assert the command, the trim/refusal,
      and undo/redo. Mutation-verified: dropping `paneComposed` → the no-jump test fails; replacing the
      `addAnnotation` call with a local object → three persistence tests fail; a no-op redo → the
      redo test fails. `paneComposed` is additive to the blob, so `apply_annotations` ignores it and
      `common_blob` does not need it.

      **BLOCKED (2026-12-14, iteration 43) — the acceptance requires a page-less annotation, and
      the annotation model is page-required by frozen decision; making it optional is an un-ruled
      migration, not an iteration's call.** Iteration 42 handed this off with *"confirm the
      `Option<u32>` change is ruled before implementing — do not assume it is free."* It is not
      ruled. Every carrier checked:
      - **Model:** `Annotation.page` is a required `u32` (`src-tauri/src/model/mod.rs:275`).
      - **Schema:** `Annotation.page INTEGER NOT NULL` (`src-tauri/src/db/schema.rs:48`), and
        `apply` runs `ADD COLUMN`-only migrations (`schema.rs:117-121`) — it cannot relax `NOT NULL`;
        a nullable column needs a full table rebuild.
      - **Writer:** `apply_annotations` addresses a *page* dictionary and silently `continue`s on a
        row whose page is absent (`src-tauri/src/editor/annotate.rs:122-127`). There is no
        document-level `/Annots` target — ISO 32000-1 §12.5 ties an annotation to a location on a
        page, and `attach_annotation` takes a `page_id` (`editor/lopdf_write.rs:394`). So a page-less
        comment either never reaches the file (silent loss on save — the "text the user wrote that
        vanishes" failure D3/D-A2 exist to prevent) or is forced onto a page (contradicting "no
        page anchor").
      - **Interchange / search / flatten:** XFDF import counts a missing page as *malformed*
        (`editor/xfdf.rs:849`) and export writes `annotation.page` directly (`xfdf.rs:241`); the
        FTS row stores `annotation.page` (`db/annotations.rs:359`); flatten groups by page
        (`editor/export.rs:43`); `SearchHit.page` is a required `u32` (`model/mod.rs:90`).
      - **Contract:** P2-D4 freezes the row as "doc + page …" (`docs/P2-DESIGN.md:39`); D-A2 says
        "The DB stays the source of truth; the file stays a projection … **No per-type persistence
        model**" (`docs/P3.1-annotations-DESIGN.md`). A page-less row is a new persistence model.
      - **No ruling exists:** the P3.6a design says nothing about comments (grep), `DECISIONS.md`
        has no amendment for page-less annotations, and §F/§F.2 are the P2.7 programme. The feature
        is *wanted* (`docs/P3.6a-FEATURE-INVENTORY.csv`: "CommentPane (list only, no pane compose)")
        but *how to model* a page-less comment is undecided.

      **RULED 2026-12-14 (user): option (b) — redefine S6.1 within the current model.**
      The pane compose box creates a **real `note` on the current page**, so it saves and
      round-trips through the existing writer, XFDF and search paths with **no migration and no
      schema rebuild**. It is presented **without a page-jump control and without a
      click-on-page origin**, which is the UX half of "two entry points, one list". The
      acceptance is amended below; the literal "no page anchor" wording is **withdrawn by this
      ruling** because the model is page-required by P2-D4 and D-A2, and a page-less row would be
      dropped silently by `apply_annotations` — the "text the user wrote that vanishes" failure
      D3/D-A2 exist to prevent.

      **Amended acceptance (binding):** a comment composed in the pane appears in the same list
      as a comment created by the page popup; the pane-composed one records the page it was
      written on, carries **no page-jump control**, and **survives a save + reopen**. Both entry
      points write through one path, so the list cannot diverge.
      **Mutation:** make the pane compose box write to a non-persisted in-memory list → the
      save-and-reopen assertion dies.

      Original analysis, kept because it is why (b) rather than (a) (was: needs a ruling):
      (a) **Schedule the model change** as its own migration — `page: Option<u32>` across model,
      schema (table rebuild), writer (a spec-legal home for a page-less annotation, which a plain
      PDF annotation lacks), XFDF, search, flatten, and undo. The largest, and the only one that
      yields a literal "no page anchor".
      (b) **Redefine S6.1 within the current model** (smallest): the pane compose box creates a
      real `note` on the current page — so it saves and round-trips — presented without a
      page-jump control and without a click-on-page origin. A design change to the acceptance
      (no longer literally "page-less"), needing sign-off but no migration.
      (c) **Accept the refusal under C-8** and drop the pane compose box from the shell.
      **Do not** fabricate a page-less row the save path drops, nor a test that manufactures the
      anchorless state the code cannot represent.

---

## P3.7 — every tool owns its panel (ruled 2026-12-14) — **[x] CLOSED at v1.7.0** (all seven rows landed; installer hand-confirmed 2026-12-23)

**Status 2026-12-21 — CLOSED at v1.7.0 (2026-12-23).** Rows P3.7.1–P3.7.7 are all `[x]`.
Ruling Q9 is met: the gate is green on `8d490a0` and the user confirmed the installer
(`DocuPro_1.6.2_x64-setup.exe`, 53,010,811 bytes, sha-256 `127c3511…`, run `50852504114`); the
tree was re-versioned to 1.7.0 and tagged. See `docs/P3-PLAN.md` § P3.6–P3.9 CLOSED at v1.7.0. The always-on
column is gone — the pane is two bands (the tool-settings region and the persistent Document
actions row) and the viewer directly after them, pinned by `src/App.page-displacement.test.tsx`.

**The defect, measured.** The P3.6 shell built a rail, a catalogue and a tab strip, and then left
`EditorPane` exactly as it was: **eight always-mounted fieldsets, 1,342 lines across four
components, stacked vertically above the viewer.** Measured from a hand test at 200% zoom, the
page does not begin until roughly **470 px down**, and at that zoom the page is wider than the
viewport, so the user scrolls on both axes to read a document. The screenshots are in the hand-test
record for 1.6.2.

**Why this is the same defect the shell existed to fix, not a new one.** The design's finding is
that DocuPro *"shipped every surface as a panel in one scrolling column, with no concept of a mode
and no summoning mechanism."* The shell added the mode (rail) and the summoning (catalogue) — but
the pane's eight sections are **already catalogue tools**, declared in `toolCatalogue.ts` as
`organize`, `redact`, `protect`, `certificate`, `compress`, `export`, `ocr`, `forms`. S4.2's
reachability guard clicks each card and asserts a surface appears. What appears is **the same
always-rendered column**, scrolled. So the cards are *reachable* but nothing is *summoned*: the
catalogue is a scrollbar, not a launcher. **Reachability without summoning is the P3.4 class with
a different coat on.**

**The ruling (2026-12-14, user: "I agree with your recommendation").** Delete the always-on
column. Each fieldset moves into the tool that owns it and opens **in the left panel beside the
page**, which S2.3 already built and which today only shows style options. Stirling PDF's
workbench is the reference: a tool is chosen from a catalogue and opens *its own* panel with the
document still mounted; closing the panel returns to the document. The page is never displaced by
a tool that is not in use.

**What stays mounted, deliberately.** Undo / Redo / Save and the page indicator are *actions taken
while working*, not settings configured once, so they remain a persistent row. Everything else is
summoned.

### Rows

- **[x] P3.7.1** **A panel host.** The left panel renders the *active* tool's settings component
  instead of a fixed column. One mount point, chosen by the tool; no tool renders itself outside
  it. Acceptance: with no tool chosen the panel shows the mode name and no settings (it already
  says "Select"); choosing `organize` renders Organize's settings **and nothing else**. Mutation:
  render every tool's settings regardless of the active tool → the "and nothing else" assertion
  dies. **This is the row that makes the other five possible.**
  **Landed 2026-12-14 (iteration 54).** `EditorPane`'s `Tool settings` region is now the host: it
  renders exactly one arm chosen by a `panelTool: "organize" | null` prop, or the annotation style
  controls when an annotation tool owns the page, or nothing when neither. `panelTool` is owned by
  `App` (not the provider) because a catalogue card reveals the document by setting `active`, which
  unmounts the provider for a beat — a choice held inside it would be lost the instant the card made
  it. `AllToolsPanel`'s `onChoose` now passes the chosen `CatalogueEntry`, so `chooseCatalogueTool`
  can summon `organize`; `ToolRail` gained an optional `onChoose` that `App` uses to clear
  `panelTool` so the rail's newer choice wins over an earlier card. `OrganizePanel`'s four fieldsets
  moved into the host (its old always-on column mount is gone — moved, not duplicated). Tests:
  `src/App.tool-panel.test.tsx`, three cases — no tool chosen names Select and shows no settings
  (Organize absent screen-wide); choosing organize shows its four legends, exactly one copy, and
  **no** annotation colour/opacity; choosing an annotation tool replaces Organize with the style
  controls. `src/App.test.tsx`'s D19 case now reaches Organize through its card (the old path —
  fieldsets mounting merely because a document is open — is the always-on column this row deletes).
  **Mutations, two, each a red→restored-green pair in `EditorPane.tsx` (the file the tests read):**
  (1) rendering the annotation style controls beside Organize → "and nothing else" dies (1 fail);
  (2) re-mounting `OrganizePanel` unconditionally in the document column → the screen-wide absence
  and "exactly one" assertions die (3 fail). The first test scoped the absence check to the panel and
  **survived mutant 2**, which exposed the hole; it now asks the whole screen, per the row's rule
  "no tool renders itself outside the host". No Rust test changed, so both Rust pins and the six
  count carriers are unchanged; `App.test.tsx` is a vitest file with no count pin.

- **[x] P3.7.2** **`OrganizePanel` moves in** — its four fieldsets (insert pages, combine, crop,
  page numbering) become the `organize` tool's panel, opened by the rail's Organize icon and by
  its catalogue card. Acceptance: neither surface is on screen with the document open and no tool
  chosen. Mutation: re-mount it unconditionally → the absence assertion dies.
  **Landed 2026-12-14 (iteration 55).** P3.7.1 did the move; this row closed the open work, the
  **rail's Organize icon**. `ToolRail` gained an optional `organizeActive` + `onOrganize`; the icon
  summons the same panel its catalogue card does, and its `aria-pressed` reports the shell's
  `panelTool`, since organize is not a pointer mode the rail could read from its own state. `App`
  toggles `panelTool` on a press. The exclusion the row implies is enforced: summoning any panel
  tool (`panelTool !== null`) now yields the page — `setActiveTool(null)` and `setRedactMode(false)`
  in an `EditorPane` effect — so an annotation tool cannot stay in force while the panel configures
  a different tool. `PanelToolId` moved to `toolCatalogue.ts` so the shell and the pane share the
  type without a component import cycle. Tests: two cases added to `src/App.tool-panel.test.tsx` —
  the rail icon opens organize (one panel, four legends, document mounted, icon pressed) and Select
  closes it; and summoning organise from its **card** yields a live Comment mode, so the exclusion
  holds for both summoning surfaces. **Mutations, three, each a red→restored-green pair:** (1) rail
  icon `onClick` a no-op → the rail case dies; (2) the yield effect drops `setActiveTool(null)` →
  the card-yield case dies (Comment stays pressed); (3) re-mount `OrganizePanel` unconditionally in
  the column → all five cases die on the screen-wide absence precondition. No Rust test changed, so
  both Rust pins and the six count carriers are unchanged; these are vitest tests, which have no
  count pin.

- **[x] P3.7.3** **Pages and export moves in** — rotate, delete, extract, split, flatten,
  watermark, compress, decrypt. These are `organize` (or its own `pages` variant) by the same
  argument: they act on the document's pages, not on the current selection.
  Landed iteration 56. The eight operations are `PagesPanel` now (a new `pages` arm in the panel
  host); the `Page` number box stays as the persistent **page indicator** (P3.7.5 keeps it beside
  Undo/Redo/Save), so "this page" has one definition whether the panel is open or not. Both the
  **Export** card and the **Compress** card summon `pages` — compress keeps its home inside and
  its D18 reachability (the moved trigger is reached through the card). `decryptCopyToFile`,
  `pendingDecrypt`/`decryptOpen` and the confirm dialog moved with the button; the read-only
  notice and the encrypted banner now name "the Pages and export panel" rather than "the editing
  pane". `PanelToolId` gains `"pages"`. Tests: new `src/App.pages-panel.test.tsx` (3 cases) plus
  updates to D18 (`src/App.test.tsx`) and the two P2.4 decrypt cases (`TextEdit.test.tsx`, which
  now mount the panel the way the shell does). **Mutation, one, red→restored-green:** re-mount an
  unconditional `Pages and export` fieldset in the document column → all three pages-panel cases
  die on the screen-wide absence precondition (the always-on column P3.7 deletes).

- **[x] P3.7.4** **Redact and Fill & Sign move in.** Both already draw on the page, so their
  settings belong beside the drawing rather than a scroll away. Redact's **"Apply N marks"**
  confirmation stays a modal — it is irreversible and its own ruling (P3.4 §5.1) says so; the
  settings that *build* the marks go in the panel.
  **Landed iteration 57.** `RedactPanel` and `FillSignPanel` no longer mount unconditionally in
  `App`'s document column; they are the `redact` and `fillsign` arms of the panel host in
  `EditorPane`, summoned by their catalogue cards, and — for redact — by the rail's Redact icon.
  `PanelToolId` gains `"redact"` and `"fillsign"`. The host's yield effect keeps each page tool's
  *own* pointer mode while clearing the others: summoning `redact` leaves `redactMode` armed and
  summoning `fillsign` leaves `fillSignMode` armed, because those modes are set from inside the
  panel, so clearing them would fight the control the user pressed (P3.7.2 cleared both
  unconditionally; that is now refined per panel). Apply remains its own destructive press, its
  button disabled with no marks pending — the row's "confirmation stays a modal" is the guarantee
  that applying is never inlined into choosing the tool. Tests: new
  `src/App.redact-fillsign-panel.test.tsx` (5 cases: absence with no tool chosen; redact card
  renders its mark-building controls and nothing of Fill & Sign; Fill & Sign card renders its
  type radios + disclosure and nothing of redact; one panel at a time replaces the other; the rail
  icon opens the redact panel and yields the page mode). `src/App.mode-panel.test.tsx` and
  `src/App.page-toast.test.tsx` updated to reach the now-owned controls through their cards.
  **Mutations, three, each a red→restored-green pair in the file the tests read:** (1) re-mount
  `RedactPanel` unconditionally in the column (`EditorPane.tsx`) → all five cases die on the
  screen-wide absence precondition; (2) make the Fill & Sign card a no-op (`App.tsx`) → the two
  Fill & Sign cases die; (3) drop `onRedact?.()` so the rail arms marking but opens no panel
  (`ToolRail.tsx`) → the rail case dies. No Rust test changed; both cargo pins and the six count
  carriers are unchanged; these are vitest tests, which have no count pin.

- **[x] P3.7.5** **The persistent row is only Undo / Redo / Save + page indicator**, and it is
  guarded as such: a test asserts the row's control count and names each, so a ninth fieldset
  reappearing above the page fails by name rather than silently eating 400 px.
  **Landed iteration 58.** The row is a named `<div role="group" aria-label="Document actions">`
  holding Undo, Redo, *Save edits…*, *Overwrite original…* and the `Page` indicator. The test names
  all four buttons **in order** (`App.persistent-row.test.tsx`), so a sixth control fails by name,
  and asserts no `fieldset`/`legend` inside the row (a tool's settings creeping back one group at a
  time). **Overwrite stays in the row deliberately:** UX §6.2 lists it beside *Save edits…* as a
  save flow, and D2/UX-512 require it to be a separate, named confirmation — it is not a setting,
  and folding it into *Save* would violate its ruling. **Delete annotation left the row.** It was
  the sixth button, permanently disabled with nothing selected; UX-404's "selecting enables Delete
  annotation" puts it in the tool-settings region beside the selection. It is not dropped: the
  mounted test selects the highlight on the page, finds Delete in the settings region, presses it,
  and asserts exactly one `remove_annotation` for that mark — and that the row is byte-for-byte the
  same list afterwards. `EditorPane.test.tsx`'s old "Delete is disabled with nothing selected" case
  moved with the control (now: absent in both the settings region and the row while nothing is
  selected). **Mutations, three, each a red→restored-green pair in the file the tests read
  (`EditorPane.tsx`):** (1) re-add a Delete button to the row → all three cases die on the named
  list; (2) delete the `{selected ? …}` Delete block from the settings region → the two
  selection cases die (the capability moved to a place that renders nothing); (3) put a `fieldset`
  back inside the row → the "no fieldset in the row" case dies. No Rust test changed; both cargo
  pins (1223/127, 1350/0) and the six count carriers are unchanged; vitest moved 417 → **420**
  (the new file's three cases), which has no pin.

- **[x] P3.7.6** **The page is not displaced while no tool is chosen.** A mounted test: with a
  document open and no tool selected, the viewer's top edge is within a stated distance of the
  content top (a measured bound, not "looks right"). This is the row that stops the defect
  returning: every previous attempt at this pane was reverted by accretion, and an unpinned
  layout drifts back.
  **Landed iteration 59.** The last always-mounted settings block above the viewer was the
  "Edit text" picker (`TextEditPanel`, a `fieldset` with no tool chosen). It is now the `textedit`
  arm of the panel host, summoned by a new **Edit text** catalogue card (`PanelToolId` gains
  `"textedit"`); its unconditional mount is gone — moved, not deleted, so the run list, the edit
  form, the refusal text and the substitution/ActualText notices all still exist, found by their
  labels in the panel. The guard is `src/App.page-displacement.test.tsx` (3 cases at landing,
  **red before**: the third band was `Edit text (page 1)`; 4 after D-1b, iteration 62). Because
  jsdom has no layout engine, the bound is the
  **DOM stack** between the content top and the viewer, not pixels: `CHROME_BANDS = 2` names the
  two bands a user sees above the page — the tool-settings region (saying "Select", owning no
  fieldset) and the persistent *Document actions* row — in order, and asserts the viewer is the
  very next element after the pane. A ninth fieldset re-added above the page fails by name and
  by position; a summoned tool must render *inside* the one settings band, not as a new one.
  **Known gap closed (iterations 61→62):** iteration 61 found that the guard read only
  `pane().children`, so a settings surface mounted one level up — an `App`-level sibling before the
  pane inside `.content` — survived all three cases (mutation-verified). Iteration 62 closed it
  (`D-1b`): a fourth case walks the whole content column above the pane via `abovePane()`, exempting
  the same transient `status`/`alert`/`dialog` lines `bands()` exempts, and asserts it is empty. The
  "ninth fieldset re-added above the page fails by name and by position" claim now holds for the
  whole column, not only a band *inside* the pane.
  **Mutations, two, each a red→restored-green pair in the file the guard reads:** (1) re-mount
  `TextEditPanel` unconditionally after the actions row (`EditorPane.tsx`) → all three cases die
  (band count 3, last band named "Edit text (page 1)", viewer not preceded by the pane); (2) make
  the `textedit` card a no-op (`App.tsx`) → the reachability case `'textedit' — 'Edit text'`
  dies. `TextEdit.test.tsx`'s `mountEditor` now summons `textedit` by default (the picker lives
  there), the read-only case still mounts `pages` for its Decrypt control. No Rust test changed;
  both cargo pins (1223/127, 1350/0) and the six count carriers are unchanged; vitest moved
  420 → **424** (the new file's three cases plus the new reachability id), which has no pin.

- **[x] P3.7.7** **`OcrPanel` moves in — the last tool surface.** Discovered while landing P3.7.6:
  `App` still mounted `<OcrPanel>` unconditionally for every open document, and its catalogue card
  ("Scan and recognise text") declares `surface: "panel"`. So it was the same defect P3.7.6 fixed
  for the text picker, one surface over — a card that promised a panel reaching a surface already
  on screen, and a tool rendering itself outside the one host. The plan's own premise names `ocr`
  among the eight sections P3.7 exists to move ("Everything else is summoned"). Acceptance: with
  no tool chosen, the OCR region is not mounted; choosing the card summons it *inside* the
  tool-settings band, and automatic recognition at import (P3.5 Q5) is untouched.
  **Landed iteration 60.** `ocr` is the sixth `PanelToolId` arm; `OcrPanel` is the panel host's
  `ocr` arm, summoned by its card (the `chooseCatalogueTool` gains an `ocr` branch), and its
  unconditional `App` mount is gone — moved, not deleted, so the manual `index_document` re-run
  and its copy (automatic first, manual second) still exist, found by their labels in the panel.
  Guard `src/App.ocr-panel.test.tsx` (4 cases, **red before**: the absence case found the region
  mounted, `getAllByRole` would have found a stray second copy, and the "one panel at a time"
  case kept the text picker beside OCR). The reachability probe's comment is corrected: its card
  click is now load-bearing, and absence is pinned by the dedicated file rather than by S4.2's
  reachability guard (which proves reachability, not absence).
  **Mutations, three, each a red→restored-green pair in the file the guard reads:** (1) re-mount
  `<OcrPanel>` unconditionally in the document column (`App.tsx`) → all four cases die on the
  screen-wide absence precondition; (2) make the `ocr` card a no-op (`App.tsx`) → the three
  summoning cases die; (3) drop the `ocr` arm from the panel host (`EditorPane.tsx`) → the three
  summoning cases die and the reachability case `'ocr' — 'Scan and recognise text'` fails by name.
  No Rust test changed; both cargo pins (1223/127, 1350/0) and the six count carriers are
  unchanged; vitest moved 424 → **428** (the new file's four cases), which has no pin.

**Do not** delete a capability while moving it. Every control that exists today must exist in its
new home, found by its label, before the old mount is removed. The migration order is
**P3.7.1 → P3.7.2 → P3.7.3 → P3.7.4 → P3.7.5 → P3.7.6 → P3.7.7**; a row may not merge with the next.

**Stirling is read for design, not copied.** Its workbench shape (catalogue → tool owns its panel
→ document stays mounted) is the transferable idea. Its backend, its server model and its tool
*set* are not this app's, and no code is transplanted.

---

## P3.7d — the three defects the 1.6.2 hand test found in the shell itself

Found by the user on the installed 1.6.2 build, 2026-12-14. All three are **shell** defects — the
catalogue, the tab strip and the side-panel gate — not editing defects, and two of them are
mine from S1.1/S4.1.

- [x] **D-1 (blocking) — closing the `All tools` tab is a one-way door.**
  `setAllToolsOpen` is called in exactly two places: `useState(true)` (`src/App.tsx:62`) and
  `setAllToolsOpen(false)` on close (`:188`). **Nothing ever sets it back to `true`.** The Home
  surface's `All tools` button and the tab's own `onSelect` both call `openToolsPanel`, which sets
  `toolsPanelOpen` — the panel — but the tab that is its navigation surface is gone, so the panel
  opens with no way to return to it and no way to reach the catalogue again for the rest of the
  session. This is the Q2a **independent lifetimes** rule applied in one direction only: the panel
  outlives the tab (correct), but the tab cannot be re-created (wrong). Independence means neither
  is the other's prisoner, in both directions.
  **Fix:** a way back that does not depend on the closed tab existing — the Home surface's
  `All tools` button must both restore the tab (`setAllToolsOpen(true)`) and open the panel; the
  Menu should offer the same entry. When the tab is restored it must select (the panel is open),
  not appear inert.
  **Acceptance (mounted):** close the tab → the panel is still open → go Home → press `All tools`
  → the tab is present **and** the panel is open; and pressing `All tools` in the Menu does the
  same from a document. **Mutation:** make the Home button call only `openToolsPanel` (today's
  behaviour) → the restored-tab assertion dies.
  **Landed iteration 61.** `openToolsPanel` (`src/App.tsx`) now `setAllToolsOpen(true)` **and**
  `setToolsPanelOpen(true)`; both the Home button and the tab's `onSelect` already call it, so both
  restore the tab. A new Menu item `All tools` (View group, `Menu.tsx`) is the route back from a
  document; it is reached via `Menu`←`Toolbar`←`App` (a new `onOpenTools` prop on `Menu` and
  `Toolbar`, forwarded in `App.tsx`). The Menu sits in the toolbar, which `chrome-hidden` does
  **not** hide (`App.css:304–306`), so this is also a catalogue entry point while side panels are
  hidden — a partial answer to D-2, which stays a separate row. New guard file
  `src/App.all-tools-restore.test.tsx` (two mounted cases: Home-button restore, Menu restore from a
  document; each asserts the tab is present **and** `aria-selected="true"` **and** the panel is
  open, so a restore that re-opens only the panel fails by name). **Mutation, red→restored-green in
  the file the guard reads:** reverting `openToolsPanel` to `setToolsPanelOpen(true)` only
  (`App.tsx`) makes **both** cases die at `Unable to find role="tab" /all tools/i`; `git diff
  --stat` named `App.tsx` and restoring gave 2/2 green. Both cargo pins (1223/127, 1350/0) and the
  six count carriers are unchanged; vitest moved 428 → **430** (the new file's two cases), no pin.

- [x] **D-1b (discovered iteration 61) — P3.7.6's displacement guard cannot see an `App`-level
  mount above the pane.** While landing D-1, the P3.7.6 guard (`src/App.page-displacement.test.tsx`)
  was mutation-tested with a `<section aria-label="Ghost settings"><fieldset>…` inserted as an
  `App`-level sibling *before* the pane (i.e. between `.content`'s top and the viewer). **The mutant
  survived all three cases:** the helper reads only `pane().children`, so a settings surface mounted
  one level up displaces the page while being invisible to every `bands()` assertion. This is the
  gap iteration 60's `Learned` note named ("a guard that only reads the pane's children also misses
  an `App`-level mount") but did not fix, and it means P3.7.6's stated mutation ("a ninth fieldset
  re-added above the page fails by name and by position") is **not** actually met.
  **Fix:** extend the guard to read the whole content column above the viewer — everything before
  the pane inside `.content`, excluding transient lines (status/alert/dialog) exactly as `bands()`
  does — and assert it is empty; plus keep the "viewer is the pane's next sibling" check.
  **Acceptance (mounted):** insert an always-mounted `<section>` before the pane → the new case
  fails by the section's name; remove it → green. **Mutation:** the App-level `<section>` above the
  pane; the three existing cases stay green and only the new case may die (that asymmetry is the
  proof the new assertion is load-bearing). Verified red on the clean tree is impossible (there is
  no band), so this is a guard task: red-before means "with the defect restored", green means
  "clean".
  **Landed iteration 62.** `abovePane()` walks `pane().parentElement.children` up to the pane,
  skipping transient `status`/`alert`/`dialog` lines (the same exemption `bands()` makes, so the
  indexing line is not a band). New fourth case
  `leaves nothing in the content column above the pane, where bands() cannot look` asserts the
  precondition `pane().parentElement === .content` and that the column is empty. **Mutation,
  red→restored-green in the file the guard reads:** an `App`-level `<section aria-label="Ghost
  settings">` inserted before `<EditorPane>` (`App.tsx`) made **only** the new case die, naming
  `Ghost settings`, while the three existing cases stayed green; `git diff --stat` named `App.tsx`
  and restoring gave 4/4 green. vitest 430 → **431**; both cargo pins and the six count carriers
  unchanged.

- [x] **D-2 — `All tools` is only reachable when side panels are shown.**
  **Corrected 2026-12-15 (iteration 66).** This row's original framing (kept below as the reason,
  per D-3's convention) opened with a premise the tree denies, in the present tense and guarded by
  nothing: *"the tab strip is inside the chrome that `chromeHidden` hides"*. It never was.
  `<TabStrip>` renders as a **sibling** of `<main className="workspace">` (`App.tsx:439` vs `:456`),
  so a `.workspace.chrome-hidden …` selector cannot reach it; no `.chrome-hidden` rule names
  `.tab-strip` at all (`App.css:331-339` hides only `.sidebar`, `.search-sidebar`, `.metadata`);
  and `Menu.tsx` hides nothing at all: the cited `:196` is the `role="menuitem"` button's opening tag,
  whose `onClick` calls `onToggleChrome()` (`:201`) and whose label mentions `chromeHidden`
  (`:204`) — a handler and a label, not a rule. The row's own sibling guard says the opposite in as
  many words: *"the tab strip is the other route and also survives"*
  (`src/App.focus-tools.test.tsx:112`). Measured at the commit that added the row (`4b9260c`), the
  tab strip was already outside `.workspace` (line 408, before `<main>` at 425), so the sentence
  was false when written and stayed false. **What was actually true, and what the fix addressed:**
  the *panel* both the tab and the Menu open was styled away by
  `.workspace.chrome-hidden .tools-panel { display: none }` (S1.2) — the "present in the DOM,
  absent to the user" class, not a missing entry point. That diagnosis appears correctly in the
  "Landed iteration 63" paragraph below and is unchanged; only the premise above it was wrong.
  This is the L-1…L-5 / iteration-46 defect class one carrier further — committed text asserting a
  fact the source denies, read by no guard — and it matters because a later iteration trusting it
  would go hunting for a `.chrome-hidden .tab-strip` rule that does not and should not exist.
  Docs-only: `git grep` over `src/`, `src-tauri/src/` and `src-tauri/tests/` finds no reader of this
  file, so the suite cannot move.

  *Original framing (was the reason; superseded by the correction above in its first two
  sentences):* the tab strip was said to be inside the chrome `Menu.tsx` hides with `chromeHidden`,
  so hiding side panels was said to remove the library, the search column **and the catalogue's
  only entry point**. Hiding the side panels is a *reading* choice; it must not take the tool
  catalogue away — that part stands, and is what the fix protects.
  **D-1 (iteration 61) supplies the likely mechanism:** the new `All tools` item lives in the Menu,
  which `chrome-hidden` does not hide, and it calls `openToolsPanel` — restoring the tab and opening
  the panel.
  **Landed iteration 63 — and the diagnosis was narrower than "no entry point".** D-1's Menu item
  *is* a working route, but the panel it opens was **styled away**: `.workspace.chrome-hidden
  .tools-panel { display: none }` (added with S1.2) hid the very panel both the Menu item and the
  tab open. So in focus mode the controls succeeded, `toolsPanelOpen` became true, the panel
  rendered in the DOM — and the browser painted nothing. That is the P3.4 "present in the DOM,
  absent to the user" class, not a missing control. **Decision: Menu-only, no toolbar button.**
  The Menu sits in the toolbar, which `chrome-hidden` does not hide (P1.9 D8), so it is a stable
  entry point in every mode; a second toolbar button beside Open would duplicate a control that
  already works, and the plan asks for the smallest route that survives. Fix: **drop `.tools-panel`
  from the focus-mode hide rule**, so focus mode hides the library, search and metadata — the
  reading reference material `docs/UX-DESIGN.md` §2.1 scopes it to — and leaves the catalogue panel
  visible. Two guards, one per half of the bug:
  1. `tests/app_css_chrome.rs::the_focus_mode_still_hides_the_panes_but_not_the_tool_panel` reads
     `App.css` (the file that carried the defect) and asserts no `.chrome-hidden` rule hides
     `.tools-panel`, while asserting the two sidebars *are* hidden so it cannot pass on a rule that
     hides nothing. jsdom cannot see `display: none`, so a mounted test cannot catch this half.
  2. `src/App.focus-tools.test.tsx` mounts the app, turns focus mode on through the Menu, opens the
     catalogue from the Menu, and summons Organize — the reachability half.
  **Mutation-verified, both red→restored-green in the file the guard reads:** restoring
  `.workspace.chrome-hidden .tools-panel` in `App.css` (CAUGHT by `scripts/mutate.sh`, exit 0);
  deleting the Menu's `All tools` item in `Menu.tsx` (CAUGHT — the mounted case could not find its
  entry). Both `git diff --stat` named the guarded file. vitest 431 → 432; one new Rust test, so the
  six carriers moved 1223/127 & 1350/0 → **1224/127 & 1351/0**, Windows 1329 → 1330 (= 1351 − 3 −
  20 + 3 − 1), all measured not incremented.

- [x] **D-3 — two search surfaces, one of them redundant.**
  `SearchPane` renders in its own `search-sidebar` column (`App.tsx:434`) **and** the catalogue
  lists `Find text` (`toolCatalogue.ts:130`, `surface: "viewer"`). Two entry points to one
  capability, in two different places, neither acknowledging the other — and the catalogue's
  version does not own a panel, so its card scrolls to a column that may be hidden by D-2.
  **RULED 2026-12-14 (user): option (b) — keep both, but the card must open the column.**
  Search stays visible while reading, and the catalogue's `Find text` card stops pretending to be a
  surface of its own. It becomes an honest launcher: choosing it opens the search column (and the
  document view, since that is where the column lives), rather than declaring `surface: "viewer"`
  and pointing at something it does not own. The `search-sidebar` column is **kept** — the cost of
  option (a), losing a search box while reading, was refused.

  **The acceptance has two halves and both are load-bearing:**
  1. The card's declared `surface` is changed from `"viewer"` to whatever the guard can *mount and
     assert*, so S4.2's reachability case for `search` names the column it actually opens. A card
     whose declaration and destination disagree is the P3.4 defect, and the reachability guard is
     the only thing that can catch it.
  2. Choosing the card **opens the column**. Asserted on the mounted app: with the column closed,
     choose the card, and the column is present. Mutation: make the card a no-op → the case dies.
  **Do not** remove the column (that was (a), refused), and do not leave `surface: "viewer"` while
  changing only the click handler — that would leave the declaration lying.

  Original framing, kept as the reason (was: ruling needed): the user's stated preference was
  that search belongs **inside All tools only** and the dedicated column should go; on the cost
  being stated — losing a search box visible while reading — the user chose (b) instead. That is a
  layout decision with a real cost — the search column is visible while reading, which the
  catalogue is not — so it is recorded as a ruling request rather than assumed:
  (a) **search becomes a catalogue tool with its own panel** (the user's preference): the
  `search-sidebar` column is removed, `SearchPane` moves into the panel host as `panelTool:
  "search"`, and the catalogue's `surface` changes from `viewer` to `panel` so the reachability
  guard follows it; (b) keep both but make the catalogue card *open the column* rather than
  pretending to be a surface of its own; (c) keep both as they are.
  **Do not implement (a) or (b) without the ruling.** Whichever lands, the reachability guard must
  be updated in the same commit: `surface` is what S4.2 asserts, so a card that lies about where it
  leads is the P3.4 defect again.

  **Landed iteration 64, option (b).** The card's `surface` changed `"viewer"` → **`"column"`**, a new
  kind that names what actually appears: a surface mounted by default beside the page that a card
  *opens*. `App` gained `searchOpen` (default `true`, so search stays visible while reading as the
  ruling requires); the `search-sidebar` `<aside>` is now rendered only when it is true and carries
  its own close control (`aria-label="Close Search"`) and `aria-label="Search"`, matching the All
  tools panel and Comments pane. `chooseCatalogueTool` opens the column for the `search` card rather
  than clearing `panelTool`. The reachability guard (`src/App.reachability.test.tsx`) grew a `close`
  hook on `SurfaceProbe`: for a `column`, it closes the surface **before** the card is clicked and
  asserts it is gone, so the click is the only thing that can bring it back — otherwise the
  always-mounted column would satisfy `find()` whether or not the card does anything (the S4.2b
  vacuity, one surface-type over). **Mutation-verified, in the file the guard reads:** making the
  `search` arm a no-op in `App.tsx` (today's behaviour) made the `search` case die at
  `Unable to find role="complementary", name: "Search"` (`git diff --stat` named `App.tsx`); restoring
  `setSearchOpen(true)` gave 14/14 green. vitest **432 unchanged** — the case already existed and was
  strengthened rather than added, so no count carrier moved; both cargo pins (1224/127, 1351/0)
  unchanged. `docs/UX-DESIGN.md` §2.2 now records the column as closable.

- [x] **D-4 (discovered iteration 65) — the `Find text` card is dead in focus mode.**
  D-3 made the card call `setSearchOpen(true)`; D-2 (correctly, per `docs/UX-DESIGN.md` §2.1) left
  `.workspace.chrome-hidden .search-sidebar { display:none }` in place and guarded it. In focus
  mode the card therefore succeeded, `searchOpen` went true, the column mounted in the DOM — and
  the browser painted nothing. That is the D-2 defect one surface over: a control that succeeds
  while its result is absent to the user, in this case a *card whose whole job is to open a
  surface that CSS hides*. The catalogue is reachable in focus mode at all (D-2's point), so its
  cards must work there; a launcher that silently no-ops in one mode is a launcher that lies.
  **Fix:** choosing `Find text` while the chrome is hidden also restores the chrome
  (`if (chromeHidden) toggleChrome()`), the same thing Menu → "Show side panels" does — a surface
  the user explicitly asks for must become visible. Guarded on `chromeHidden`, so a normal reading
  session is left exactly as it is. `docs/UX-DESIGN.md` §2.1 keeps its literal meaning: focus mode
  still hides the search column; the card is what brings it back.
  **Acceptance (mounted):** close the column → enter focus mode → open the catalogue → choose
  `Find text` → the column is mounted **and** `.workspace` no longer carries `chrome-hidden`.
  **Landed iteration 65.** New guard file `src/App.focus-search.test.tsx`, two cases: the
  focus-mode restore (red before, named after the mutation below) and a normal-session case that
  fails if the restore is unconditional. **Mutations, each in `App.tsx` (the file the guard reads)
  and each red→restored-green:** (1) dropping `if (chromeHidden) toggleChrome()` (the defect,
  restored) kills case 1 at `expected true to be false`; (2) making the toggle unconditional
  (`toggleChrome()` with no guard) kills case 2 — the pair is load-bearing, one mutation per case.
  `git diff --stat` named `App.tsx` both times. vitest 432 → **434**; no Rust test changed, so both
  cargo pins (1224/127, 1351/0) and the six count carriers are untouched.

**Order:** D-1 first (it is a trap: the product becomes unusable), then D-2, then D-3 once ruled.
D-1 and D-2 need no ruling — both restore behaviour the design already promises. D-4 (discovered
while landing D-3) is the interaction of the two, and is the same class.

---

- [x] **D-5 (found 2026-12-15 on the 1.6.2 build) — Protect and Sign are still always on screen.**
  **Renumbered from D-4:** iteration 65 claimed D-4 for the focus-mode search restore before this
  row was written, so this is the next free letter. The two are unrelated.
  **Corrected 2026-12-15 (iteration 67): Sign belongs to `certificate`, not `fillsign`.** The row
  below said *"`fillsign` for signing"* and *"choosing `fillsign` shows Sign's"*. The tree denies
  both: `SignAction`/`SignDialog` is the **cryptographic** flow, and its catalogue card is
  `certificate` (`label: "Use a certificate"`); `fillsign` is declared `label: "Fill & Sign"` and
  its panel says in terms *"No certificate, no level, no verdict. That is `SignDialog`'s
  cryptographic flow"* (`FillSignPanel.tsx:21`). `docs/P3.3a-fill-and-sign-DESIGN.md` §10.2 forbids
  the two appearing adjacent, so a "Sign…" control inside the Fill & Sign panel would be the
  defect, not the fix. The original wording is kept below as the reason; the implementation and its
  guard (a case asserting Sign is *absent* from the Fill & Sign panel) use `certificate`.
  `App.tsx:581` renders `<ProtectAction>` and `:583` renders `<SignAction>` **unconditionally** in
  the persistent document row, so both appear for every open document whether or not the user has
  chosen anything. The user's report is exact: *"protect and sign buttons at the bottom … should
  only appear once selected in All Tools."*

  **This is P3.7's own defect, one row over.** P3.7 moved eight settings surfaces into the panel
  host, and the two file-level actions were left in the always-on row with a comment arguing for
  it — *"Placed beside Sign for the same reason Sign sits beside the badge: the file-level actions
  are found together."* That is the same reasoning the design's finding rejects: a surface that is
  always there is a surface the user must ignore.

  **It is also a duplicate, not the only route.** `toolCatalogue.ts:87` already declares
  `id: "protect"`, `label: "Protect a PDF"`, `surface: "dialog"`, and the reachability guard opens
  it. So the bottom button is a second way to the same dialog — the catalogue is the destination,
  the button is clutter.

  **Fix:** remove both from the persistent row. `ProtectAction` and `SignAction` mount only inside
  their tool's panel (`protect`, and `fillsign` for signing), so the action is summoned like every
  other. **Do not delete the dialogs** — they are the destinations the catalogue cards already
  assert.

  **What must survive, and is the risk in this row:** `SignatureBadgeChip` stays where it is. It is
  a *report*, not an action, and **D-SG7 requires the badge to be rendered, not merely computed** —
  a signature the user cannot see is a check they cannot benefit from. Move the buttons, keep the
  badge. Removing the badge as well would satisfy the complaint and lose the feature.

  **Acceptance (mounted), three parts:**
  1. With a document open and **no tool chosen**, neither "Protect…" nor "Sign…" is in the
     persistent row.
  2. Choosing the `protect` card shows Protect's surface; choosing `certificate` shows Sign's, and
     the Fill & Sign panel carries none (corrected above).
  3. The signature badge is **still present** with no tool chosen.

  **Mutations:** (a) re-mount `ProtectAction` unconditionally → case 1 dies; (b) remove the badge
  from the persistent row → case 3 dies. Both directions, because this row can be "fixed" by
  deleting too much.

- [x] **D-6 (found 2026-12-15 on the 1.6.2 build, blocking) — the Protect dialog has no background.**
  `src/App.css:1372` sets `background: var(--surface)` on `.protect-dialog`, and **`--surface` is
  defined nowhere** in the app: `src/theme/tokens.css` defines `--bg`, `--bg-panel`, `--bg-hover`,
  `--text`, `--text-muted`, `--border`, `--accent`, `--danger` — and no others. Every other token
  used in `App.css` is one of those or has a fallback (`var(--bg-hover, rgba(...))`,
  `var(--bg-selected, ...)`); this one has neither.

  A `var()` that resolves to nothing makes the declaration **invalid at computed-value time**, so
  the element falls back to `background: initial` — **transparent**. The page text paints through
  the dialog and it is unreadable and unusable, which is exactly what the user reported: *"the
  popup protection menu is completely translucent and unworkable."*

  **The fix is one token, and the choice must not be invented:** use the token the design already
  means by a surface — `var(--bg-panel)` — or add `--surface` to `tokens.css` in **both** themes
  with a stated value. Prefer reusing `--bg-panel`: a new token for one use is how a second
  undefined token gets written. **Add the dark-theme value too** (the dialog is themed by that file
  and a light value in dark mode is the same defect one theme over).

  **Guard — and this is the row's real content:** a missing custom property is invisible to every
  mounted test, because the element exists and has a class. The guard must **read `App.css` for
  every `var(--name)` and assert `--name` is defined in `tokens.css`** (either as a definition or a
  fallback in the `var()` call). `app_css_chrome.rs` already reads `App.css`; add the check there.
  **Mutation:** add a `var(--ghost)` declaration → the guard fails naming `--ghost`. Without that
  mutation the guard is just the fix restated.

  **Same class as D-2** (a CSS rule that hid a surface) and worth naming as such: **a defect that
  exists only in the stylesheet passes every mounted assertion.** Two of the three D-2 guards read
  CSS for exactly this reason. **Search the rest of `App.css` for other unresolved `var()` while
  there** — a second one is one grep away and the guard will find it.

  **Done (iteration 68).** Fixed with `background: var(--bg-panel)` in `App.css` (reused, not a new
  token; defined in both themes). The grep the row asked for found **the second unresolved token**:
  `.comment-notice { color: var(--muted); }` at `App.css:1122`, no fallback — changed to
  `--text-muted`. Three guards in `tests/app_css_chrome.rs`:
  `every_variable_app_css_uses_resolves_in_tokens_css` (reads every `var(--name)` in `App.css`,
  requires each to be defined in **every** `:root` theme block of `tokens.css`, or carry a
  fallback), its parser self-test `the_var_parser_reports_a_missing_token_and_accepts_a_fallback`
  (fed the defect shape), and `the_protect_dialog_paints_an_opaque_background` (the dialog must
  not resolve to `transparent`, which the general guard would accept).
  **Mutations (both in `App.css`, runtime-read harness, CAUGHT):** `color: var(--ghost)` in
  `.comment-notice` → the resolution guard fails naming `--ghost`; deleting `background` from
  `.protect-dialog` → the opaque-background guard fails. Count pins moved +3 in both shapes:
  1227/127 and 1354/0; Windows floor 1333.

- [x] **D-7 (found 2026-12-15, same report) — the Protect dialog cannot be moved.**
  *"Also there should be a possibility to move it around to position it conveniently."* Today it is
  `position: absolute; top: calc(100% + 6px); left: 0` inside `.protect-action` — pinned under its
  button, covering the page header (visible in the screenshot: it overlaps the document title and
  page number).

  **Do not build a general dragging framework for one dialog.** The smallest honest thing: a drag
  handle (the dialog's `<legend>` or a header strip) that on pointer-drag sets a translation offset
  on the dialog, **clamped to the viewport** so it cannot be dragged out of reach, and **reset when
  the dialog closes** so the next open is in a predictable place. Persisting a position across
  sessions is not wanted — one dialog's remembered spot is a configuration the user did not ask for.

  **Accessibility, because a drag-only control is one:** the offset must be settable by keyboard too
  — arrow keys on the handle — so a user who cannot drag can still move it. That is the same
  argument the rest of this product makes for every pointer-only path.

  **Acceptance (mounted):** open Protect → the dialog is present; drag its handle by (dx, dy) → it
  moves; drag far past the viewport edge → the position is clamped, dialog still on screen; close
  and reopen → back at its origin. **Mutations:** drop the clamp → clamp case dies; don't reset on
  close → reset case dies.

  **Not a modal.** The existing comment (`App.css:1352`) is right: the Protect dialog deliberately
  sits in the toolbar strip so the user can see which file they are about to protect. Keep that.
  The fix is a background and a position, not a modal conversion.

  **Done (iteration 69).** The `<legend>` is the handle: focusable (`tabIndex={0}`), drag with the
  primary pointer, arrow keys move it by 10px, and it carries `cursor: grab`. The offset is a
  `translate()` on the fieldset, so the dialog is still the toolbar-strip fieldset and not a modal.
  `clampOffset` keeps the whole box inside `window.innerWidth/innerHeight`; the resting box is
  captured at drag start (a transform does not change layout, so a browser's rect is stable —
  jsdom's stub is not, which is why the base is captured rather than re-read per move).
  `ProtectAction` owns the offset and resets it to `DIALOG_ORIGIN` in `close()`, so reopening is
  predictable; nothing is persisted.

  Four mounted cases in `ProtectDialog.test.tsx` (red before: the handle did not exist):
  drag moves it, the drag is clamped at both viewport edges, arrow keys move it, close-and-reopen
  returns it to `""` (no transform). **Mutations, both in `ProtectDialog.tsx` (the file the tests
  exercise):** making `clampOffset` return `next` unclamped → only the clamp case dies; deleting
  `setOffset(DIALOG_ORIGIN)` from `close` → only the reset case dies. Both restored and re-confirmed
  green. vitest 438 → **442**; no Rust test changed, so both cargo pins and the six count carriers
  are unchanged.

- [x] **D-8 (found 2026-12-15 on the 1.6.2 build, on top of D-7) — the legend spills out of the
  dialog, and the drag handle can be dragged off-screen with it.**

  Two separate faults, both reported from one screenshot.

  **(a) "The Protect with password title is spilling out of the top border."** The dialog is a
  `<fieldset>` whose `<legend>` is the handle. A `<legend>` is **not** laid out inside its
  fieldset's border box the way a normal child is: the UA positions it against the fieldset's
  top border, and **the fieldset does not clip it** (default `overflow: visible`). The D-7
  transform (`translate(...)`) moves the fieldset, and the legend moves with it, but the box
  it is drawn against is the border box — so the caption sits *on* and then *above* the border
  line rather than inside a header area. Fix by making the header a **real element inside the
  padding**, not a legend: replace the `<legend>` with a header `<div className="protect-dialog__
  header">` holding the title text, or give the dialog `padding-top` that accounts for the legend
  and a `position: relative` header. **Do not** merely add `overflow: hidden` to the fieldset:
  that would clip the legend's descenders and is the same class of guess that produced this.
  The acceptance is positional and must be asserted, not eyeballed: the title's `getBoundingClientRect().top`
  is **inside** the dialog's rect (not above its top edge).

  **(b) "It should also be draggable by everywhere on the dialog except for the text boxes, tick
  boxes and buttons — once the title is dragged beyond the viewport edge it cannot be dragged back
  as the title gets hidden."** The handle is the legend, a single ~20 px strip at the top. Once
  the clamp lets the legend sit at the viewport edge, the only grab point is under the cursor's
  neighbour and effectively lost; and the user's real point is simpler: **the whole dialog should
  be a drag target except its controls.**

  Make `onPointerDown` a handler on the **dialog itself**, which ignores a press whose
  `event.target` is an `input`, `textarea`, `select`, `button`, `label`, `a`, or anything inside
  them (`closest("input, textarea, select, button, label, a, [role='button']")`). Keep the header
  as a handle too for the keyboard path (`tabIndex`, `onKeyDown`) — that part is correct and must
  stay. Keep the viewport clamp, and **keep the reset-on-close**.

  **One thing that must change with (b):** the clamp currently allows the box to reach the
  viewport edge exactly. With the whole dialog as the handle that is fine (anywhere on it is
  grabbable), but the *title* is no longer the only affordance, so the clamp's meaning is now
  "the box is on screen", not "the handle is reachable". State that in the row's note rather than
  leaving the old assumption in the code.

  **Acceptance (mounted), four cases:**
  1. pressing on the title and dragging moves the dialog;
  2. pressing on a text input does **not** move it (the target check is load-bearing — a
     handler on the dialog without the exclusion makes every field untypeable);
  3. pressing on a checkbox label does not move it;
  4. the title's top is inside the dialog's top (the spill assertion).
  **Mutations:** drop the `closest(...)` exclusion → case 2 dies (a press in the password field
  starts a drag instead of focusing it); drop the header/legend fix → case 4 dies.

  **Done (iteration 82).** The `<legend>` is replaced by `<div className="protect-dialog__header">`
  inside the fieldset's padding, with `aria-labelledby` wiring it as the dialog's name (the
  fieldset's automatic label is gone with the legend). It keeps `data-testid`,
  `tabIndex={0}` and `onKeyDown` for the keyboard path. `onPointerDown`/`Move`/`Up`/`Cancel` are on
  the dialog (`startDrag` ignores a target matching `input, textarea, select, button, label, a,
  [role='button']` via `closest`). The clamp bounds are unchanged — its note now states the
  meaning is "the box is on screen", not "the handle is reachable", because the whole dialog is
  the handle. Reset-on-close is unchanged.

  Four mounted cases in `ProtectDialog.test.tsx` (D-8 describe): drag from the title; press in a
  text input does not drag while the dialog body still does; press on a permission label does not
  drag (and the tick still toggles); the title's top is inside the dialog's rect (modelled from
  the mounted DOM's tag because jsdom has no layout: a `<legend>` is placed at `top - 9`, a normal
  child at `top + 12`, and the structural `tagName !== "LEGEND"` is asserted too). **Mutations in
  `ProtectDialog.tsx` (the file the tests exercise):** deleting the `closest(...)` line → the two
  exclusion cases fail; restoring the header as a `<legend>` → the spill case fails at
  `expected 71 to be >= 80`. Both restored and re-confirmed green. vitest 442 → **446**; no Rust
  test changed, so both cargo pins and the six count carriers are unchanged.

## P3.8 — the selectable-text layer (scheduled by the 2026-12-14 ruling)

**Why this is a phase and not a task:** S5.1 asked for "Recognize text" in the *selection menu*,
and there is no selection surface to put it in. Recognised text is stored only in FTS5 by ruling
**Q2** (D-C6), no pixel→PDF mapping exists by ruling **Q6** (D-C10), and the page renders as a
raster `<img>` with `user-select: none`. Reversing Q2 and Q6 is a programme, not an iteration.

**The phase's own scope, in dependency order.** Each row needs its own design note before code,
and the design must say what it does to the released statement *"you cannot select, copy, or
highlight recognised text on the page in this release"* (`docs/RELEASE-NOTES.md`):

- **[x] P3.8.1** Decide and record **C-8's replacement**: what the product says once text *is*
  selectable, and what remains true (e.g. that the layer is derived and may be imperfect).
  **Done (iteration 84, 2026-12-16).** Wording recorded in `docs/P3.8.1-statement-DESIGN.md` §2
  (the single source for P3.8.2–P3.8.6): *"Selectable text from recognition — and it can be
  wrong."* beside the limits — derived from recognition and may be imperfect, invisible by
  construction, no claim of recognition accuracy is made, English only and Windows only are
  unchanged. The retired clause is gone from `docs/RELEASE-NOTES.md` (the 1.6.0 paragraph is
  corrected to historical wording and §1.6.2 carries the replacement); guarded by
  `the_selectable_text_statement_replaces_the_refusal_and_states_its_limits` in
  `src-tauri/tests/release_version.rs`, mutation-verified (old clause restored; a limit dropped).
- **[x] P3.8.2** **Pixel→PDF coordinate mapping** — reverses Q6/D-C10. **DONE 2026-12-17**:
  design note `docs/P3.8.2-coordinate-mapping-DESIGN.md` (governed: added to
  `GOVERNED_DOCS` in `docs_citations.rs`). The mapping is the four-row `/Rotate` table measured
  through `PdfProvider::render_page_at` on a 200×300 page with a PDF rect at 120..130 × 140..170
  (r0/r90/r180/r270 all reproduce the measured ink to the pixel), a normalisation that treats a
  non-multiple of 90 as 0 (measured: PDFium ignores it), the content-box origin subtracted
  before the flip, and `points = pixels / scale` (the viewer's own relation). Bound: exact for
  the four rotations, `±0.5 px` = `±0.5/scale` pt worst case. **It names but does not fix** the
  `current_rotation` inherited-`/Rotate` gap — the mapping must not build on that reader until
  a second inheritable-attribute reader exists beside `inherited_box`. **No code in this row**:
  the arithmetic the later rows call. The requirement is not met by the note alone: **P3.8.2
  requires a tested transform that survives zoom, rotation and scroll, and a stated accuracy
  bound** — the note states the bound (§5) and derives the table, but the transform is **not yet
  implemented in code and no test pins it**. That implementation/test is owed by the row that
  writes the layer (P3.8.3, when it adds the text layer) and must be a permanent test, not a
  probe. Probes `tmp_p38_measure*.rs` and `tmp_p38_probe.rs` all removed; the probe numbers are
  recorded in §2 of the note.
- **[x] P3.8.3** **An invisible text layer over the page raster** (PDF text rendering mode 3), or a
  DOM overlay derived from it — reverses Q2/D-C6. The choice matters: a real PDF layer makes text
  selectable *and* copyable, and makes the artefact durable outside the app. **It also owes
  P3.8.2's unmet requirement: a tested transform that survives zoom, rotation and scroll** (the
  P3.8.2 note's four-row `/Rotate` table, implemented and pinned by a permanent test — not a
  probe — with the stated accuracy bound).
  **Done (iteration 85, 2026-12-17).** A real PDF text layer in rendering mode 3: the design note
  `docs/P3.8.3-invisible-text-layer-DESIGN.md` chooses it over a DOM overlay and records the
  font/encoding rule (Helvetica/WinAnsi; an unencodable word is refused and reported, never
  substituted). `editor/ocrgeom.rs` implements the four-row `/Rotate` table
  (`pixel_to_pdf`, `pdf_to_pixel`, rect pair, `upright_rotation`, `scrolled_pixel_to_page_pixel`)
  with tests pinning the measured ink, zoom, scroll, the integer raster dims and the ±0.5 px
  bound; `editor/ocralayer.rs` writes the invisible layer (`write_invisible_layer`) with
  copy-on-write resources and an appended stream, never editing an existing one. The inherited
  `/Rotate` gap is fixed through `inherited_page_attribute` beside `inherited_box`, used by both
  it and `current_rotation`. PDFium-gated `tests/ocr_layer.rs` pins the four rows against real
  ink and confirms the layer extracts and paints nothing. Measured quirk recorded in §6: PDFium's
  text extractor drops unrotated y > rotated height on `/Rotate 90`/`270` pages, for plain text
  too. No recognition wiring (P3.8.4), no UI.
- **[x] P3.8.4** **Write recognised words onto the page** at recognition time instead of FTS-only,
  with the FTS index still built from the same words (one source, two readers).
  **Done (iteration 86, 2026-12-18).** Design note
  `docs/P3.8.4-recognition-layer-DESIGN.md` (governed: added to `GOVERNED_DOCS`). The OCR path
  returns the recognised `RecognizedWord` list once and consumes it twice: `classify` builds the
  FTS text and `write_layered_copy` writes the invisible layer into a new sibling
  `"{stem} (searchable N).pdf"` chosen with `next_derived_path`; the original stays byte-identical
  (D-2) and the copy refuses to overwrite its source. The copy's location is recorded under
  `layer_key` with the content hash, and `stored_layer_path` resolves it only while the hash
  matches and the file exists; `document_location`, `get_document_page_text` and
  `get_page_text_runs` read through it, while write paths keep the original. The command layer
  passes a target from `run_index`, `index_document` and `spawn_import_and_index`; the
  FTS-only wrapper keeps existing OCR tests from writing beside fixtures. Encrypted documents
  remain FTS-only (recorded boundary). Tests: 4 plain units (layer copy/source untouched, source
  refusal, same word list, layer pointer) and the PDFium-and-engine-gated
  `a_scanned_page_is_written_into_a_searchable_copy_and_indexed_from_the_same_words`.
- **[x] P3.8.5** **Per-page image-only state exposed to the frontend** — today only document-level
  counts exist (`IndexStatus.pagesImageOnly`), so "selecting text on an image-only page" cannot be
  evaluated per page.
  **Done (iteration 87, 2026-12-18).** Design note
  `docs/P3.8.5-per-page-image-only-DESIGN.md` (governed: added to `GOVERNED_DOCS`). The stored
  `IndexStatus` now carries `page_outcomes` (copied from the summary by `mark_complete`; empty on
  progress/failed/skipped statuses and omitted when empty), so `get_index_status` and the
  `index://status` event expose the per-page `PageOutcome` records to the frontend without a
  second derived list. The TS mirror adds the `PageOutcome` union, optional `pageOutcomes` on
  `IndexStatus`/`IndexSummary`, and the pure helpers `pageOutcome` and `isImageOnlyPage` (unknown
  is not image-only). Tests: `per_page_outcomes_reach_the_stored_status` (wire tags checked),
  `a_stored_status_without_page_outcomes_still_reads`, and `src/api/types.test.ts`. No UI and no
  selection menu.
- **[x] P3.8.6** **S5.1 itself** — "Recognize text" in the selection menu, on the surface that
  now exists. Then **S5.2**, the menu anchored to the selection.
  **Done (iteration 88, 2026-12-18).** Design note `docs/P3.8.6-selection-menu-DESIGN.md`
  (governed: added to `GOVERNED_DOCS`). `SelectionMenu.tsx` lays a selectable DOM text layer
  over the raster from `get_page_text_runs` (the real PDF text layer, including recognised
  words), and opens a selection menu anchored to the selection's own box (never the pointer):
  row 1 icons Copy/Highlight/Underline/Strikeout, row 2 labelled Copy text and, when the page is
  not born-digital (`pageOutcome` is `recognised` or `isImageOnlyPage` is true; `textLayer` and
  unknown withhold it), "Recognize text" which runs `index_document`. On a page with no text
  layer the drag selects a region (the image-only case). Where the page's text is derived from
  recognition the menu quotes P3.8.1 §2 verbatim, limits included. Automatic indexing at import
  is untouched (Q3). Tests: `src/components/SelectionMenu.test.tsx` (7) and the release-version
  guard's exact statement check against the component source.

**STARTED 2026-12-16 (operator: "Start P3.8").** Each row was a design note first, code second
— a later row may not be started while its predecessor is `[ ]`.

**P3.8.1–P3.8.6 are DONE; no P3.8 row is startable.** P3.8.1 recorded the replacement statement
(`docs/P3.8.1-statement-DESIGN.md` §2, updated `docs/RELEASE-NOTES.md`); P3.8.2 recorded the
pixel→PDF mapping (`docs/P3.8.2-coordinate-mapping-DESIGN.md`); P3.8.3 chose the real PDF text
layer and wrote it (`docs/P3.8.3-invisible-text-layer-DESIGN.md`), the four-row mapping
(`editor/ocrgeom.rs`) and the inheritable `/Rotate` fix; P3.8.4 wired recognition to the layer
(`docs/P3.8.4-recognition-layer-DESIGN.md`) so the same word list feeds FTS and a searchable
copy; P3.8.5 exposed per-page `PageOutcome` state through `IndexStatus` and the frontend helpers
(`docs/P3.8.5-per-page-image-only-DESIGN.md`); P3.8.6 put S5.1's "Recognize text" in the
selection menu and anchored it to the selection (S5.2). **CLOSED at v1.7.0** (2026-12-23) on the
user’s confirmation of the installer (Q9). P3.9's backlog gate cleared once P3.8 and C-9/U-3 were
`[x]`; P3.9.1–P3.9.6 landed and **P3.9 also closed at v1.7.0**; no row is startable.

## Backlog — P3.9 (gate cleared: P3.8 and C-9/U-3 are `[x]`; ruled 2026-12-16)

**Ruled 2026-12-16 (operator): P3.9 (six rows) goes in the backlog, to be taken up only once these
two are completed:**

1. **P3.8 — the selectable-text layer** (six rows; `P3.8.1` first — what the product says once
   text becomes selectable).
2. **C-9 / U-3** — rotate/delete don't enter the undo stack; a command-signature change.

**So no P3.9 row is startable until P3.8 and C-9/U-3 are both `[x]`.** The P3.9 rows are recorded
here in dependency order, in the plan, so they cannot be lost — but nobody picks one up before
the gate above clears:

- **[x] P3.9.1** the `Signer` trait (P12 + Windows store behind one seam) — the one that makes
  the listed-but-unusable Windows store able to sign. **Landed 2026-12-18:** `signer.rs`
  (`Signer` trait), `ImportedIdentity` implements it in `cms.rs`, and `StoreSigner` in
  `winstore.rs` signs through CNG/CryptoAPI without exporting the key. The Windows signing path
  needs a Windows run to execute; Linux proves both transports through one `&dyn Signer` helper
  and the off-Windows refusal. Next row: P3.9.2.
- **[x] P3.9.2** the signing ceremony panel (a panel arm; the `certificate` card's surface
  changes `dialog` → `panel` in the same commit). **Ruled 2026-12-16: a panel beside the page,
  not a dialog sequence; the confirm-seal step stays a dialog.** See
  `docs/P3.9-SIGNING-FRAMEWORK-PLAN.md` §5a. **Landed 2026-12-19:** persisted ceremony table
  (`unsigned` / `partially-signed` / `sealed` / `rejected`) and commands; `SigningCeremonyPanel`
  in the `certificate` panel arm, with `SignDialog` as the confirm-seal dialog; store certificates
  with a private key are selectable and sign through `sign_document_with_store_certificate`
  (`StoreSigner`, key stays in the OS); badge carries `ceremony` beside the four-state verdict;
  rejecting records a state and leaves the file untouched. Next row: P3.9.3.
- **[x] P3.9.3** the audit trail (append-only, local). **Landed 2026-12-19:** `db/audit.rs` and the `CeremonyAudit` table, with SQLite triggers refusing UPDATE and DELETE; `ceremony::begin`/`seal`/`reject` append `opened`, `identity-chosen`, `level-chosen`, `signed` and `rejected`, and `record_verification` appends a changed verification verdict from `signature_badge`. Every step carries its timestamp, survives a close/reopen, and has no UI mutation path (no audit IPC call or mutating command). Next row: P3.9.4.
- **[x] P3.9.4** the verification report (printable, states the badge's limits). **Landed 2026-12-19:** `editor/signature/report.rs` builds a printable PDF from the badge's evidence lines, the ceremony state and the persisted audit trail, with a fixed limits section (local anchor only, no revocation data fetched, not a timestamped proof); `save_verification_report` writes it to a user-chosen path and the signing ceremony panel offers the save button. Next row: P3.9.5.
- **[x] P3.9.5** signature fields (owner + state). **Landed 2026-12-19:** `db/signature_field.rs` and the `SignatureField` table store a field's owner and `unsigned` / `signed` state across a reopen; `list_signature_fields` and `add_signature_field` expose them to the signing ceremony panel, which lists fields and adds one by owner; sealing the ceremony marks the document's unsigned fields signed and rejecting leaves them unsigned. Next row: P3.9.6.
- **[x] P3.9.6** partial / rejected signing. **Landed 2026-12-19:** a failed signing attempt is a persisted partial state: `commands::finish_signing` seals on success and calls `ceremony::record_failure` on error (both sign commands use it); `CeremonyAudit` gains a `failed` step with the non-secret reason; `SigningCeremony` gains `last_failure` (additive column migration) and stays `partially-signed` (or preserves an existing sealed/rejected state), with signature fields left unsigned and no partial signed PDF on disk; sealing or rejecting clears the transient reason while keeping the audit row; the verification report states a stopped or rejected ceremony and the last failure; the ceremony panel shows the failure and re-reads after a failed attempt. No P3.9 row remains.

**The plan-of-record for P3.9 is `docs/P3.9-SIGNING-FRAMEWORK-PLAN.md`** (licence/runtime check,
what DocuPro already has, the UX conformance rules, and the out-of-scope list). Read it before
starting any row; it says Documenso is the reference, not a code port (AGPLv3, server-shaped).

**The ordering is the operator's, and it is a backlog gate — not a preference.** An iteration that
finds P3.8 or C-9/U-3 open and a P3.9 row closed must **not** start the P3.9 row: report
`NEXT BLOCKED` naming which of the two prerequisites is still open.

## P3.10 — View modes, zoom-to-fit and the thumbnails pane (scheduled 2026-12-23; target 1.8.0) — **[x] CLOSED at v1.8.0** (2026-12-24, hand-confirmed installer)

**The design is `docs/P3.10-view-modes-DESIGN.md` (governed; 26 decisions frozen, grilled with the
operator 2026-12-23). Read it before any row.** The phase finishes the P3.6 row's undelivered
half: page layouts (single / continuous / facing / continuous facing), zoom-to-fit (fit page /
fit width / fit height / actual size), and a thumbnails navigation pane. **Not in scope:**
autoscroll, the zoom floating menu, and the rest of `docs/P3-PLAN.md` §2.

**All six rows landed 2026-12-23; the phase CLOSED at v1.8.0 on 2026-12-24** — the user hand-tested `DocuPro_1.8.0_x64-setup.exe` (run 51473774098 at 1f3c1e8, sha-256 825d0bfb…) and confirmed it. See `docs/P3-PLAN.md` § P3.10 CLOSED at v1.8.0.
Six rows, dependency order. P3.10.1–P3.10.6 are `[x]`; no P3.10 row is startable. The phase is
not closed until the user confirms an installer (Q9).

- **[x] P3.10.1 — the viewer's layout model.** `ViewerPane` gains a layout state
  (`single` / `continuous` / `facing` / `continuous-facing`), persisted app-wide
  (`reading.layout`), chosen from the View menu ("Page layout"), exposed on `ViewerHandle`
  (`getLayout` / `setLayout`) like zoom. Acceptance: switching layout keeps the same document
  and the same current page; the chosen layout is read back on the next launch.
  **Landed 2026-12-23:** `ViewerPane` owns `layout` locally (default `single`), reads/writes
  `reading.layout` via `get_app_state`/`set_app_state`, sets `data-layout` on the viewer root,
  and exposes `getLayout`/`setLayout` on `ViewerHandle`; the View menu carries a "Page layout"
  group (Single / Continuous / Facing / Continuous facing) with `aria-pressed`. Mounted test
  `src/App.layout.test.tsx` (2 tests). Next row: P3.10.2.
- **[x] P3.10.2 — the virtualised strip.** continuous and continuous-facing render in a
  windowed strip of pages (viewport ± 1 page/spread), one `get_document_page_render` call per
  mounted page, far renders released, overlays attached per page (annotations, forms, text
  runs, redaction, fill-sign). Acceptance: a 10-page document in continuous mounts only the
  nearby pages; a jump lands on its target page.
  **Landed 2026-12-23:** `ViewerStrip.tsx` owns the continuous strip: units for all pages,
  only the active page ± 1 unit is mounted (one per-page render call, far rasters released on
  unmount, spacers keep the scroll range stable), and each page stage mounts its own overlays
  (annotations, forms, text runs, redaction, Fill & Sign). `ViewerPane` keeps `page` as the
  page under the viewport, scrolls a command/jump target into view, and gates the single-page
  render path off while the strip is active. Mounted test `src/App.layout.test.tsx` (+2 tests).
  Next row: P3.10.3.
- **[x] P3.10.3 — zoom-to-fit.** Fit page, Fit width, Fit height, Actual size in the View
  menu ("Zoom to fit"); scale computed against the page column and re-fitted live when a pane
  opens/closes; Fit height = the tallest page fitted to the viewport height (one scale for the
  strip); Actual size = scale 1.0; persisted (`reading.fit`). Acceptance: Fit width fits the
  page column; opening a side panel re-fits; the choice is read back on the next launch.
  **Landed 2026-12-23:** `ViewerPane` owns `fit` locally (`page` / `width` / `height` /
  `actual`), persists `reading.fit`, measures the `.viewer-canvas` content box with
  `ResizeObserver` and recomputes the continuous scale live; the nominal page size is learned
  from each page's first render (Fit height fits the tallest page known so far, one scale for
  the strip); the View menu carries "Zoom to fit"; the viewer root carries `data-fit`. Mounted
  tests `src/App.layout.test.tsx` (+4 tests). Next row: P3.10.4.
- **[x] P3.10.4 — facing spreads.** cover page alone on the right, then 2-up spreads, an odd
  tail alone on the left; spread width from the rotated page dimensions; the page indicator
  shows the range in facing; `step` moves by the spread. Acceptance: a 5-page document in
  facing shows page 1 alone on the right, then (2,3), (4,5); the indicator reads the range; a
  jump to page 3 shows the spread (2,3).
  **Landed 2026-12-23:** `stripUnits` groups facing layouts as cover (right), 2-up spreads,
  odd tail (left); `ViewerStrip` renders facing one spread at a time, continuous layouts keep
  the ±1 window. `ViewerPane` shows the spread range in the indicator, steps by the spread,
  and fits the facing width from the sum of the pages' rotated rendered widths. The facing
  unit carries `data-align` (right/left/center) and `.strip-unit` aligns accordingly. Mounted
  tests `src/App.layout.test.tsx` (+4 tests). Next row: P3.10.5.
- **[x] P3.10.5 — the thumbnails pane.** a sidebar navigation pane (toggle in the View menu),
  small-scale renders through the existing page-render command, click = jump to that page.
  Acceptance: the pane appears beside the Library; renders call the existing command with the
  thumbnail scale; clicking a thumbnail changes the page.
  **Landed 2026-12-23:** `ThumbnailsPane.tsx` is a sibling of the Library aside, toggled from the
  View menu ("Show/Hide thumbnails pane"); each page renders through `get_document_page_render` at
  `THUMBNAIL_SCALE` (0.25) and clicking a thumbnail jumps the viewer through the existing
  bookmark/hit jump path; focus mode hides the pane and opening it restores the chrome. Mounted
  tests `src/App.layout.test.tsx` (+3 tests). Next row: P3.10.6.
- **[x] P3.10.6 — close-out.** the memory budget re-measured with facing layouts and recorded
  in the design note; the Reachability table filled with the mounted App tests; `docs/P3-PLAN.md`
  row and `docs/RELEASE-NOTES.md` §1.8.0 written; the six version carriers to 1.8.0; guards green.
  **Landed 2026-12-23:** the memory budget was re-measured through `RenderService` and recorded
  as the table in `docs/P3.10-view-modes-DESIGN.md` §8 (a 6-page facing window is 0.71 MiB of
  text or 1.87 MiB of scanned pages at zoom 2.0; 6.96 MiB at the provider's maximum; the 900-page
  facing walk peaked at 121.19 MiB against the 200 MiB budget); §6 names the mounted App tests;
  the P3.10 row in `docs/P3-PLAN.md` and `docs/RELEASE-NOTES.md` §1.8.0 are written; the six
  version carriers are at 1.8.0; the close-out guard is `tests/p3_10_closeout.rs` (+2 plain
  tests). No P3.10 row remains startable.

Each row names its mounted-App test in `src/App.layout.test.tsx` (see the design note's §6
Reachability table). No closed decision is reopened; S5.1/S5.2 anchors, the shell rulings and
the overlay anchors stay.

---

## P3.11 — Reading comfort — **[x] CLOSED at v1.9.0** (2026-12-25, hand-confirmed installer)

**Design: `docs/P3.11-reading-comfort-DESIGN.md` (governed; decisions frozen). Read it before any
row.** Autoscroll, the zoom floating menu, reading reflow, read-aloud, OS shell preview/thumbnail
handlers, default-PDF manager. **P3.11.1–P3.11.6 are `[x]` at 1.9.0; no row remains startable.**
The phase **CLOSED at v1.9.0** on 2026-12-25: the user hand-tested `DocuPro_1.9.0_x64-setup.exe` (run 51833190516 at 1be016d).

- **[x] P3.11.1 — autoscroll.** View-menu toggle "Autoscroll"; a continuous slow scroll of the page column; pauses on pointer/keyboard, resumes on release; works in every layout.
- **[x] P3.11.2 — the zoom floating menu.** Ctrl+scroll / wheel zoom shows a floating menu overlaying the page with the zoom steps; choosing a step applies it.
- **[x] P3.11.3 — reading reflow.** View-menu "Reflow": a single-column text view built from the extracted text; the page remains the document of record; leaving restores the page.
- **[x] P3.11.4 — read aloud.** View-menu "Read aloud": reads the current page's text through the OS speech engine (no network); stops on navigation.
- **[x] P3.11.5 — OS shell preview/thumbnail handlers.** A Windows shell extension registering a thumbnail and a preview handler for PDFs (read-only). Registration manifest `src-tauri/resources/shell/registration-manifest.json`, NSIS hook `src-tauri/shell/installer-hooks.nsh`, COM DLL crate `src-tauri/shell` built and staged by `scripts/build-shell-handlers.ps1` in both Windows workflows; `src-tauri/tests/shell_handlers.rs` guards the manifest, hook, bundle and build wiring. Linux gate covers the manifest only.
- **[x] P3.11.6 — default-PDF manager + close-out.** Settings dialog Default PDF row (`src/components/SettingsDialog.tsx`) with explicit Confirm/Cancel; `src-tauri/src/default_pdf.rs` registers per user under the Windows association rules and opens Windows Settings to confirm (never writes `UserChoice`); commands `default_pdf_status` / `register_default_pdf` / `remove_default_pdf` (`confirmed: true` required); `src-tauri/tests/default_pdf.rs` (+6) and `src-tauri/tests/p3_11_closeout.rs` (+2); Reachability §6; docs; `RELEASE-NOTES.md` §1.9.0; all eight version carriers to 1.9.0.

---

## P3.12 — Forms & signing leftovers — **all rows `[x]` at 1.10.0; awaiting the installer hand test (Q9)**

**Design: `docs/P3.12-forms-leftovers-DESIGN.md` (governed; decisions frozen). Read it before any
row.** Runs after P3.11. **P3.12.1–P3.12.5 are `[x]` at 1.10.0; no row remains startable.** The
phase is `[~]` until the user confirms an installer (ruling Q9).

- **[x] P3.12.1 — image Fill & Sign.** A PNG/JPEG image placed as a page overlay with the permanent "Visual signature — no cryptographic weight" label; no cryptographic verdict.
- **[x] P3.12.2 — form field authoring.** A Prepare Form mode creating a field (text, checkbox, radio, list, dropdown, signature) with a name, position, size and required flag, saved as a real AcroForm field.
- **[x] P3.12.3 — barcode fields.** PDF417 and QR field types written as real widgets with an `/AP` appearance; no decoding.
- **[x] P3.12.4 — auto-detect form fields.** A detect pass proposing fields from the page's text runs; the user accepts a proposal (never auto-created silently).
- **[x] P3.12.5 — FDF form-data import/export + close-out.** FDF beside XFDF (`editor::xfdf::{export_fdf,parse_fdf}`; commands `export_fdf` / `save_fdf` / `import_fdf`; `FdfPanel` reached from **All tools → Export/Import FDF**; `src-tauri/tests/fdf_form_data.rs` +11, `src-tauri/tests/p3_12_closeout.rs` +2); Reachability table; docs; `RELEASE-NOTES.md` §1.10.0; carriers to 1.10.0. Counts: plain **1364/131**, included **1495/0**, Windows floor **1473**; vitest **508 passed in 55 files**.

---

## P3.13 — Text editing polish: overflow-edit UX — **[x] CLOSED at v1.11.0** (2026-12-29, hand-confirmed installer)

**Design: `docs/P3.13-text-editing-polish-DESIGN.md` (governed; decisions frozen). Read it before
any row.** Runs after P3.12. **P3.13.1–P3.13.4 are `[x]` at 1.11.0; no row remains startable.**
The phase **CLOSED at v1.11.0** on 2026-12-29: the user hand-tested `DocuPro_1.11.0_x64-setup.exe` (run 52423126430 at 1eb5902) — ruling Q9 met, verdict 2026-12-29 *"it works"*.

- **[x] P3.13.1 — in-refusal alternatives.** On a fits-width refusal, offer shrink-the-replacement, reduce the run's font size, or extend to the following line when one follows; a chosen shrink (`Tz`) or reduced font size (`Tf`) is applied for that showing operation and restored after it, while a choice below its readable floor still refuses honestly. `src-tauri/tests/text_polish.rs` (+8), `src/App.text-polish.test.tsx` (+3).
- **[x] P3.13.2 — multi-line growth.** Allow the replacement to span the end-of-line boundary as a multi-line reflow when a following line exists and the line-level path refuses; the overflow (replacement remainder and old line tail) wraps at a word break onto the following line, prepended to its text, when that line is a single same-font run and still fits the content box. `src-tauri/tests/text_polish.rs` (+5), `src/App.text-polish.test.tsx` (+1).
- **[x] P3.13.4 — the alternatives on a merged run (hand-test round 1 defect).** On a merged run (the picker's "combines N fragments" run) a chosen shrink/font-size must apply to the whole merged showing operation (or, where its fragments cannot be wrapped by one showing, the refusal says why the chosen fit cannot apply, in its own words); extend works for a merged run too; when no fit is applied the message differs from the original refusal. Merged-run fixture in `src-tauri/tests/text_polish.rs` (+3); mounted test in `src/App.text-polish.test.tsx` (+1). Counts: plain **1391/131**, included **1522/0**, Windows floor **1500**; vitest **524 passed in 56 files**.
- **[x] P3.13.3 — copy affordance + close-out.** A **Copy replacement** action in the refusal message copies the typed replacement to the clipboard; Reachability table filled with real tests; docs; `RELEASE-NOTES.md` §1.11.0; all eight carriers to 1.11.0. `src/App.text-polish.test.tsx` (+1 in the same 56 files), `src-tauri/tests/p3_13_closeout.rs` (+2). Counts: plain **1388/131**, included **1519/0**, Windows floor **1497**; vitest **523 passed in 56 files**.

---

## P3.14 — On-page text editing — **[x] CLOSED at v1.12.0** (2026-12-29, hand-confirmed installer)

**Design: `docs/P3.14-on-page-text-editing-DESIGN.md` (governed; decisions frozen). Read it before any row.** The inline edit box on the page, the rail mode, the live preview, and the refusal at the box. **P3.14.1–P3.14.3 are `[x]` at 1.12.0; no row remains startable.** The phase **CLOSED at v1.12.0** on 2026-12-29: the user hand-tested `DocuPro_1.12.0_x64-setup.exe` (run 52625715429 at 0fb44a5) — ruling Q9 met, verdict 2026-12-29 *"it works now"*.

- **[x] P3.14.1 — rail mode, inline box, preview, commit.** An **Edit text** rail icon switches the viewer into text-edit mode (the panel toggle stays as an alias). Clicking a run on any visible page opens an inline box over it: a mask over the run's rect, the preview text in the run's font/size (Helvetica fallback), a visible ✓/✕ bar. Enter/✓ commits one write; Escape/✕ cancels; click-outside commits when valid; one box at a time; a list pick on another page navigates there first. Mounted-App test in `src/App.on-page-edit.test.tsx` (+4). Counts: plain **1391/131**, included **1522/0**, Windows floor **1500**; vitest **528 passed in 57 files**.
- **[x] P3.14.2 — refusals at the box + panel-list fallback.** A refused commit shows the message in a strip under the inline box, keeps the box open with the typed text, and offers the P3.13 alternatives and **Copy replacement** there; a chosen alternative re-issues the edit. The panel keeps the run list as the fallback for overlapping / box-suspicious runs; a list pick opens the same inline box on that run. Mounted-App test in `src/App.on-page-edit.test.tsx` (+2). Counts: plain **1391/131**, included **1522/0**, Windows floor **1500**; vitest **530 passed in 57 files**.
- **[x] P3.14.3 — close-out.** Reachability table filled with real tests (plus the panel-toggle alias row); the P3.14 row in `docs/P3-PLAN.md` §1; `RELEASE-NOTES.md` §1.12.0; the eight carriers to 1.12.0; the close-out guard `src-tauri/tests/p3_14_closeout.rs`. Mounted-App test in `src/App.on-page-edit.test.tsx` (+1: the panel toggle stays an alias for the Edit text rail mode). `src-tauri/tests/p3_14_closeout.rs` (+2). Counts: plain **1393/131**, included **1524/0**, Windows floor **1502**; vitest **531 passed in 57 files**.

---

## P3.15 — Accessibility suite — **[x] CLOSED at v1.13.0** (2026-12-30, hand-confirmed installer)

**Design: `docs/P3.15-accessibility-suite-DESIGN.md` (governed; decisions frozen). Read it before any row.** The tags tree, the reading-order view, autotag, the accessibility checker and its report. **P3.15.1–P3.15.4 are `[x]`; the phase CLOSED at v1.13.0** on 2026-12-30: the user hand-tested `DocuPro_1.13.0_x64-setup.exe` (run 52775194156 at 776eaab) — ruling Q9 met, verdict 2026-12-30 *"it works"*.

- **[x] P3.15.1 — the tags tree.** All tools → **Accessibility check and tags** opens the Accessibility panel: it reads `/StructTreeRoot` and shows the tree (role + preview), a details strip (role, `/Alt`, reading position) and a click-to-highlight of the node's content on the page. A no-tree document says so. `src-tauri/tests/accessibility.rs` (4 plain tests: roles/alt/previews/reading order + content, untagged, nested subtree + depth-first leaves, no-text figure); mounted test in `src/App.accessibility.test.tsx` (2 tests) plus the reachability probe. Counts: plain **1397/131**, included **1528/0**, Windows floor **1506**; vitest **535 passed in 58 files**.
- **[x] P3.15.2 — reading order + reorder.** The reading-order overlay numbers the leaf text-bearing tag nodes on the page in `/K` order (a subtree moves as one unit); move a node up/down and the change is written to a new copy. No tree → no fabricated order. `src-tauri/tests/accessibility.rs` (5 new tests: the sibling swap, the subtree as one unit, the untagged refusal, the first/last refusal, the new sibling copy leaving the source untouched); `move_reading_order_node` (gated at `EditKind::Content`, listed in `GOVERNED`); mounted test in `src/App.accessibility.test.tsx` (`the reading-order overlay numbers the nodes and a move writes a new copy`). Counts: plain **1402/131**, included **1533/0**, Windows floor **1511**; vitest **536 passed in 58 files**.
- **[x] P3.15.3 — autotag.** The deterministic heuristics pass tags headings (size relative to the page body), baseline-grouped paragraphs, bullet/number lists and image figures, wraps the page content in MCIDs and writes a `/StructTreeRoot` to a new sibling copy; Form XObject text and figures without `/Alt` are reported in the honest left summary. `src-tauri/tests/accessibility.rs` (4 new tests: tagged structure + left summary, new copy leaving the source untouched, already-tagged refusal, nothing-to-tag refusal); `autotag_document` (gated at `EditKind::Content`, listed in `GOVERNED`); mounted test in `src/App.accessibility.test.tsx` (`autotag writes a structure tree to a new copy and reports what was left`). Counts: plain **1406/131**, included **1537/0**, Windows floor **1515**; vitest **537 passed in 58 files**.
- **[x] P3.15.4 — the checker, the report, the `/Lang` / `/Title` edits, and close-out.** The checker runs on demand (`check_accessibility`) and names each finding with a code (`NO_TAGS`, `NO_LANG`, `NO_TITLE`, `NO_ALT`, `NO_TABLE_HEADER`, `NO_FORM_LABEL`, `READING_ORDER`), listing contrast and screen-reader simulation as **"not checked"**; `export_accessibility_report` writes a self-contained HTML report beside the document; `/Lang`, `/Title` and `/Alt` are collected as pending and `save_accessibility_changes` (gated at `EditKind::Content`, in `GOVERNED`) writes them in one new copy. `src-tauri/tests/accessibility.rs` (7 new plain tests: the named findings + not-checked list, figure/table/label findings, the compliant document, the reading-order disagreement, the self-contained report, the one-copy save, and the refusals); `src-tauri/tests/p3_15_closeout.rs` (2 plain tests: the close-out record and its parser self-test); mounted tests in `src/App.accessibility.test.tsx` (`the checker lists its findings and the report is written`; `saves the pending language, title and alt edits in one new copy`); Reachability filled; docs; `RELEASE-NOTES.md` §1.13.0; the eight carriers at 1.13.0. Counts: plain **1415/131**, included **1546/0**, Windows floor **1524**; vitest **539 passed in 58 files**.

---

## P3.16 — Document production: PDF/A-2b save and standards check, comment summaries, compare files — **[x] CLOSED at v1.14.0** (2026-12-31, hand-confirmed installer)

**Design: `docs/P3.16-document-production-DESIGN.md` (governed; decisions frozen). Read it before any row.** The PDF/A-2b save and DocuPro's own standards check with an HTML report, the comment summary with the OS print verb, and Compare files. **P3.16.1–P3.16.4 are `[x]` at 1.14.0; the phase CLOSED at v1.14.0** on 2026-12-31: the user hand-tested `DocuPro_1.14.0_x64-setup.exe` (run 52852407882 at a583fe0) — ruling Q9 met, verdict 2026-12-31 *"it works"*.

- **[x] P3.16.1 — PDF/A-2b save, the standards check, and the report.** **File → PDF/A and standards check** opens the dialog. **Save as PDF/A-2b copy** writes a new sibling copy through the minimal conformance pass (XMP `/Metadata` declaring PDF/A-2b, `/OutputIntent` sRGB when missing, `/ID`, the forbidden entries — JavaScript, embedded files, encryption, `/NeedAppearances` — dropped and named); **Check current document** runs DocuPro's own PDF/A-2b rule list (`PDFA_XMP`, `PDFA_OUTPUT_INTENT`, `PDFA_NO_ENCRYPTION`, `PDFA_NO_JS`, `PDFA_NO_EMBEDDED_FILES`, `PDFA_NEED_APPEARANCES`) and lists **"not checked"** for font embedding; **Export report** writes a self-contained HTML report beside the document. The dialog says in words: *"These are DocuPro's own checks, not veraPDF and not a certification."* `src-tauri/tests/p316_pdfa.rs` (8 plain tests: the plain document's `PDFA_XMP`/`PDFA_OUTPUT_INTENT` findings + `FONT_EMBEDDING` not-checked, the JS/embedded-files/`NeedAppearances` findings by code, the encrypted fixture, the conformance pass adding XMP/OutputIntent//ID and dropping the forbidden entries, the clean-document copy, the sibling copy leaving the source untouched, the self-contained report, and the report export without overwriting); mounted test in `src/App.p316.test.tsx` (`the pdfa dialog saves a copy, checks the document and exports its report`). Implemented in `src-tauri/src/editor/pdfa.rs` (`check_pdfa`, `save_pdfa_copy` gated at `EditKind::Content` and in `GOVERNED`, `export_pdfa_report`), `src/components/PdfaDialog.tsx`, Menu -> File -> **PDF/A and standards check**. Counts: plain **1423/131**, included **1554/0**, Windows floor **1532**; vitest **540 passed in 59 files**.
- **[x] P3.16.2 — comment summaries + the OS print verb.** **Print comment summaries** (File menu) writes a new sibling copy whose pages are followed by comment-summary pages (author, date, page, type, text; one section per page the comment sits on) and hands the copy to the OS print verb (Windows `ShellExecute` "print"; Linux `xdg-open`); no raster print pipeline; the copy is named in the outcome and left in place. `src-tauri/tests/p316_print.rs` (3 plain tests: the copy handed to the print verb with all five fields, the empty-comment summary page, the per-page section grouping); mounted test in `src/App.p316.test.tsx` (`printing writes a comment-summary copy and opens the print verb`). Implemented in `src-tauri/src/editor/comment_summary.rs` (`print_comments` gated at `EditKind::Content` and in `GOVERNED`, `open_print_verb`), `src/components/PrintCommentsDialog.tsx`, Menu -> File -> **Print comment summaries**. Counts: plain **1426/131**, included **1557/0**, Windows floor **1535**; vitest **541 passed in 59 files**.
- **[x] P3.16.3 — Compare files.** The Compare panel picks the second document from the library list or **Browse…**, lists the page-level differences (pages added/removed/reordered, changed text runs with before/after, annotations added/removed) and a click jumps to the page and highlights the changed runs; Compare writes nothing. `src-tauri/tests/p316_compare.rs` (6 plain tests: identical documents, pages added/removed, reordered pages by text hash, changed runs with before/after, annotations added/removed per page, and the read-only guarantee leaving both files and the directory untouched); mounted test in `src/App.p316.test.tsx` (`the compare panel lists the differences between two documents`). Implemented in `src-tauri/src/editor/compare.rs` (`compare_documents` read-only), `src/components/ComparePanel.tsx`, All tools -> **Compare files**. Counts: plain **1432/131**, included **1563/0**, Windows floor **1541**; vitest **543 passed in 59 files**.
- **[x] P3.16.4 — the close-out.** Reachability filled with real tests; the design note status and rows; the P3.16 row in `docs/P3-PLAN.md` §1; `RELEASE-NOTES.md` §1.14.0; the eight carriers at 1.14.0; the close-out guard `src-tauri/tests/p3_16_closeout.rs` (2 plain tests: the close-out record and its parser self-test); `PROMPT.md`'s current-row sentence removed and its gate pins updated. Counts: plain **1434/131**, included **1565/0**, Windows floor **1543**; vitest **543 passed in 59 files**.

---

## P3.17 — Branding: app icon, installer art, in-app mark and brand colour — **[x] CLOSED at v1.15.0** (2027-01-02, hand-confirmed installer)

**Design: `docs/P3.17-branding-DESIGN.md` (governed; decisions frozen). Read it before any row.** The brand tile as the icon set (app, taskbar, installer, uninstaller, `.pdf` file type), the installer wizard art, the in-app mark + brand-blue accent + Settings → About, and the docs/README brand assets. **P3.17.1–P3.17.4 are `[x]` at 1.15.0; the phase CLOSED at v1.15.0** on 2027-01-02: the user hand-tested `DocuPro_1.15.0_x64-setup.exe` (run 53224431237 at 5886a7b) — ruling Q9 met, verdict 2027-01-02 *"it works"*.

- **[x] P3.17.1 — the icon set.** `brand/docupro-mark.svg` (the brand tile) and `brand/build.mjs` render `src-tauri/icons/icon.ico` (16/24/32/48/64/128/256), `src-tauri/icons/icon.png` (512), the `.pdf` file-type icon (`brand/docupro-pdf-file.svg` → the ICO/PNG the hook registers) and the installer/uninstaller icon; `src-tauri/tests/brand_assets.rs` pins the sizes and the multi-size ICO table. The `.pdf` icon is registered per-user by `installer-hooks.nsh` only when `.pdf`'s current default icon is DocuPro's own or empty, and removed on uninstall. Mounted test in `src/App.brand.test.tsx`. **Landed 2027-01-01:** `brand/build.mjs` is a dependency-free Node rasterizer writing `icon.ico` (7 sizes, DIB <=128 + PNG 256) / `icon.png` (512 RGBA) / `pdf-file.ico` / `pdf-file.png` (256 RGBA); the installer hook writes `$INSTDIR\icons\pdf-file.ico,0` only for an empty or own default icon and deletes it guarded; the Windows bundle ships the icon. `brand_assets.rs` (3 tests, incl. parser self-test) and `App.brand.test.tsx` (1 mounted test). Version carriers moved to 1.15.0 early (tag v1.14.0 exists; ahead-of-tag guard). Counts: plain **1437/131**, included **1568/0**, Windows floor **1546**; vitest **544 passed in 60 files**.
- **[x] P3.17.2 — the installer wizard art.** The NSIS installer takes the brand tile as the installer/header icon and the lockup as the welcome/finish brand image through the existing hook; the per-user install, languages and handler hooks stay unchanged. `src-tauri/tests/brand_assets.rs`; mounted test in `src/App.brand.test.tsx`.
- **[x] P3.17.3 — the in-app brand.** The toolbar's text is replaced by the small mark (SVG, explicit brand colours, same in light and dark) with an accessible label; `--accent` becomes `#005DFD` in light and a lightened variant in dark, with an `--accent-soft` token; Settings gains an **About** section (the horizontal lockup, the version, the tagline). `src-tauri/tests/brand_assets.rs`; mounted test in `src/App.brand.test.tsx`. **Landed 2027-01-01:** `BrandMark` (inline 18 px tile, explicit brand colours, `aria-label="DocuPro"`) replaces the toolbar text; `--accent` `#005DFD` light / `#5C9DFF` dark, `--accent-soft` in both themes (contrast >= 4.5:1 against `--bg`/`--bg-panel`); `BrandLockup` in Settings → About with the app version from `plugin:app|version`; `brand_assets.rs` gains `the_accent_token_is_the_brand_blue_in_both_themes` + parser self-test; `App.brand.test.tsx` has the two mounted cases. `product_name.rs` reads the mark's accessible label. Counts: plain **1440/131**, included **1571/0**, Windows floor **1549**; vitest **545 passed in 60 files**.
- **[x] P3.17.4 — the docs and the close-out.** README/docs carry the brand assets (the lockup); `RELEASE-NOTES.md` §1.15.0; the eight carriers to 1.15.0; the close-out guard `src-tauri/tests/p3_17_closeout.rs`. **Landed 2027-01-01:** README carries the horizontal lockup + tagline (`brand/docupro-lockup.svg`), `docs/UX-DESIGN.md` states `--accent` `#005DFD`/`#5C9DFF` and `--accent-soft`, `RELEASE-NOTES.md` §1.15.0 names all four rows and **awaiting the installer hand test (Q9)**, `p3_17_closeout.rs` adds 2 plain tests (the close-out record and parser self-test). Counts: plain **1442/131**, included **1573/0**, Windows floor **1551**; vitest **545 passed in 60 files**.

---

## Carried defect — fix separately, and it is part of the plan

- **[x] C-9 / U-3 (P2.7)** **Rotate and delete never enter the undo stack.**
  **DESIGN RECORDED 2026-12-18 — option (c), operator ruling: keep the derived copy, record the
  `before` snapshot, so `undo` really restores the previous state.** The design note is
  `docs/P2.7-U-3-page-op-undo-DESIGN.md` (governed: added to `GOVERNED_DOCS` in
  `docs_citations.rs`). It states the gap (from the tree at `25e501c`): `runDerived` in
  `src/components/PagesPanel.tsx` calls `rotatePage`/`deletePages` and never calls `push`; both
  are derived-file operations (`write_derived` writes a NEW file); the undo stack entries mutate
  the open document. It also states the command-signature change (a restore path: set rotation
  back to the prior value, re-insert a deleted page at its index — additive to the return
  shape), the inherited-`/Rotate` trap (undo by re-rotating is not the same as restoring an
  inherited prior value; the snapshot records present-vs-inherited and the restore can remove
  an explicit 0), and the boundaries (rotate and delete only; the copy is not deleted; no new
  UI; certification refusal unchanged).
  **Acceptance the implementation owes:** *a page rotation is one undo and undo restores the
  previous rotation* (the plan's own words; the test does not exist yet), plus a delete
  counterpart — both mutation-checked.
  **Why it is not a one-line fix:** undo needs a *before* snapshot of the page tree, and the page
  commands do not return one — a **command-signature change**, which is why it has its own
  design note; it also has its own gate (the U-3 acceptance tests).
  **Ruled 2026-12-14 (user): fix separately, and keep it on the plan.** **Startable
  2026-12-18 (operator: "can we start C-9 / U-3").**
  **DONE 2026-12-18 (iteration 89), option (c):** `rotate_page` returns the prior
  `RotationSnapshot` (`rotation` + `explicit`), `delete_pages` returns a `DeleteResult` with the
  removed-page descriptors (1-based index, rotation snapshot, page reference), and two restore
  commands (`restore_rotation`, `restore_page`) rewrite the page tree to the snapshot and write a
  derived copy (refusing under certification like the forward commands). `editor::pages` gained
  `rotation_snapshot`, `restore_rotation`, `delete_pages_recording` (unlinks the page from the
  tree while keeping its object) and `restore_page` (re-inserts at the index and restores the
  snapshot, removing an explicit `/Rotate` when the prior angle was inherited). The frontend
  `recordPageOp` helper in `EditorProvider` puts one entry per command on the existing `docKey`
  stack; `PagesPanel` records rotate and delete only (extract/split/etc. stay undo-less).
  Acceptance tests: `src/components/PagesPanel.test.tsx` (*a page rotation is one undo and undo
  restores the previous rotation*, *a page deletion is one undo and undo restores the page at its
  index*, plus the boundary that extract stays undo-less) and four `editor::pages` unit tests for
  the explicit/inherited restore and index re-insertion. All four mutation-checked.

- **[x] L-1 (loop infrastructure)** **The loop's own instruction files stated gate counts the tree
  denied.** `scripts/ralph/PROMPT.md` — injected verbatim as every iteration's initial message
  (`run-iteration.sh` reads it) — told each iteration the gate expects `525 passed, 93 ignored`
  and `618 passed, 0 ignored`, against pins of `1223 / 127` and `1350 / 0` (~700 tests stale).
  `AGENTS.md`'s standing rule called the ignored pin `74` in one place and `"exactly 76 ignored"`
  in another, against the real `127`. Nothing read either file, so they drifted exactly like the
  pins this repo centralises; a stale number in the *instruction* file is worse than in code,
  because it tells a **correct** run it is a count change and should halt.
  **Fixed 2026-12-14 (iteration 49).** `the_gate_and_the_loop_instructions_carry_the_same_pins_as_this_file`
  (`tests/test_count_pins.rs`) was extended —
  body-only, so no count moved — to require `PROMPT.md` to state both pinned count pairs and
  `AGENTS.md` to state the ignored pin in both places. Mutation-verified in the guarded files (a
  pair each, restored green after): `AGENTS.md` `exactly 127` → `126` (CAUGHT) and `PROMPT.md`
  `# 1223 passed,127 ignored` → `525,93` (CAUGHT); `cmp -l` confirmed each mutation landed and
  `git diff --stat` named the guarded file both times.

- **[x] L-2 (loop infrastructure)** **`README.md`'s PDFium note quoted a bare-run count that
  nothing measured and that had drifted ~380 tests.** L-1 fixed the same defect in `PROMPT.md`
  and `AGENTS.md` but did not cover `README.md`, which told a developer, in the present tense,
  that a bare `cargo test -- --include-ignored` (no `PDFIUM_LIBRARY_PATH`) gives **"367 passed,
  26 failed"** — a reading taken at `021124b`. Nothing read the number, so it drifted: measured
  on this tree it is **745 passed, 37 failed** (all cascading from `PdfiumUnavailable`, the lib
  binary being the first to fail, so cargo stops there). A stale count in the file a newcomer
  reads first is the same class as a stale count in the prompt.
  **Fixed 2026-12-14 (iteration 50).** The sentence now states the **pinned** suite count
  (`1350 passed, 0 ignored`, the value the gate asserts) instead of an *unpinned* failure reading,
  so the single source of truth governs it. `the_gate_and_the_loop_instructions_carry_the_same_pins_as_this_file`
  (`tests/test_count_pins.rs`) was extended — body-only, no count moved — to require `README.md`
  to contain `1350 passed, 0 ignored` **and** to *not* contain `367 passed`. Mutation-verified in
  the guarded file (a pair each, restored green after, `MUTATE_RUNTIME_READ=README.md`): the pinned
  count `1350` → `1349` (CAUGHT) and re-adding the stale `367 passed` line alongside the correct
  one (CAUGHT, proving the negative assertion is independently load-bearing); `cmp -l` confirmed
  each mutation landed and `git diff --stat` named `README.md` both times.

- **[x] L-3 (loop infrastructure)** **`scripts/ralph/README.md` documented a four-command gate,
  omitting `cargo fmt --check` and the `--include-ignored` shape, and asserted in prose that fmt
  was "not in the gate".** That file is the gate a human reads before running it. Its `## Gate`
  block listed four commands while `gate.sh` runs six, and its explanation — "`cargo fmt --check`
  is **not** in the gate: it already fails at `2cb2f2f`" — stopped being true at `144f65c`, when
  fmt became the gate's first step after `714f2a9` passed the gate and failed CI on formatting
  alone. Nothing read the file, so it drifted exactly as `PROMPT.md`, `AGENTS.md` and the root
  `README.md` did in L-1/L-2: the fourth instruction-shaped carrier still unguarded. An
  instruction file that documents four of six commands tells a correct iteration that a
  four-command run is a complete gate — which is how a red-to-CI commit ships green.
  **Fixed 2026-12-14 (iteration 51).** `scripts/ralph/README.md`'s `## Gate` block now lists all
  six commands `gate.sh` runs, with the two cargo shapes marked as separate runs and fmt first;
  the false "fmt is not in the gate" paragraph is replaced by why fmt is first. A new parser
  helper `documented_block` (reads the first fenced block after a heading, not the prose) backs a
  guard added to the **existing** `the_gate_runs_the_checks_ci_requires` body and a coverage case
  added to the **existing** `the_parity_check_reports_what_it_is_given` body — body-only, so no
  test count moved. The guard requires each of the six commands as its own line (exact match
  after stripping a trailing `#` comment; `starts_with` would let the `--include-ignored` line
  satisfy the plain-shape assertion), **and** a negative assertion that the "fmt is **not** in the
  gate" sentence is gone — because the block lives beside prose that once said the opposite, and
  `contains` over the whole file would pass against that defect. Mutation-verified in the guarded
  file (`scripts/ralph/README.md`, a pair each, restored green after,
  `MUTATE_RUNTIME_READ=scripts/ralph/README.md`, harness exit 0 **CAUGHT** each): deleting the
  `--include-ignored` line from the fenced block (block-guard caught it) and re-appending the
  stale "not in the gate" prose *alongside* the correct block (negative assertion caught it,
  proving it is independently load-bearing). The `documented_block` parser was itself
  mutation-tested: a mutant that reads prose past the fence fails
  `the_parity_check_reports_what_it_is_given` on its assertion (not a panic), so a broken parser
  fails on its own test rather than silently returning the wrong lines. `cmp`/`diff` confirmed
  each mutation landed and `git diff --stat` named `README.md` both times.

- **[x] L-4 (loop infrastructure)** **Both "Never weaken a gate" lists named a gate that no
  longer exists and omitted two that do.** `scripts/ralph/PROMPT.md` (injected verbatim as every
  iteration's instruction) and `scripts/ralph/README.md` (the rules a human reads) each carried a
  `Never weaken an admissibility gate (…)` rule. Both listed `simple-font`, which the enum
  **renamed to `font-encoding` at P2.7.5** — so the rule forbade weakening a gate the tree does
  not have — and both omitted `mirrored-text` and `degenerate-text`, two real refusals a P2.7.4
  edit could have quietly relaxed with nothing reading the rule. This is the L-1/L-2/L-3 defect
  class one carrier over: an instruction file stating a fact (`the gate set`) that the source
  denies. An iteration that trusts the stale list would feel licensed to weaken a live refusal it
  cannot see named, while guarding a name that produces nothing.
  **Fixed 2026-12-14 (iteration 52).** Both lists now name exactly the nine gates `Gate::name`
  declares, in the enum's order. The guard is a single source of truth: `declared_gate_names`
  parses the quoted arms of `Gate::name` in `src-tauri/src/editor/textedit.rs` (scoped to that
  method, stopping at the `message` doc comment, because `message` repeats the `Gate::Variant =>`
  shape without an identifier string), and `named_gates_in_weaken_rule` parses the backticked list
  inside each file's `Never weaken` parenthetical (scoped to the parenthetical, so prose mentions
  of a gate elsewhere cannot satisfy it). The two files' sets must equal the enum's set exactly —
  missing and extra both fail. Added to the **existing**
  `the_gate_and_the_loop_instructions_carry_the_same_pins_as_this_file` body, with parser coverage
  cases fed *defect* samples (a rule whose parenthetical omits a gate its prose names; an enum
  whose `message` method repeats arm strings) — body-only, so no test count moved.
  Mutation-verified in the guarded files, a pair each, restored green after:
  `MUTATE_RUNTIME_READ=scripts/ralph/PROMPT.md`, `font-encoding` → `simple-font` (the exact
  historical defect; harness exit 0 **CAUGHT**, `git diff --stat` named `PROMPT.md`), and
  `MUTATE_RUNTIME_READ=scripts/ralph/README.md`, dropping `mirrored-text` from the list (a
  *missing*-gate direction, so the check is not merely an equality satisfied by an extra name;
  harness exit 0 **CAUGHT**, diff named `README.md`).

- **[x] L-5 (loop infrastructure)** **`AGENTS.md` told every iteration the release flag was still
  `prerelease: true` and to flip it "when P2.8 ships" — after 1.0.0 had shipped and the flag had
  been flipped to `false`.** The rule file's "Version and phase numbering" section carried the
  sentence *"Release tags publish as **pre-releases** until 1.0.0. The `prerelease: true` in
  `release-windows.yml` is guarded; flip it and the guard together when P2.8 ships."* The workflow
  sets `prerelease: false` (`release-windows.yml:442`), P2.8 shipped at tag `v1.0.0`, and the tree
  is past 1.0.0 — so the rule stated, in the present tense, a pipeline the tree does not have and
  a pending action already taken. `tests/release_workflow.rs` pinned the workflow's value
  (`a_tag_publishes_a_full_release_since_1_0_0`) but nothing read what `AGENTS.md` *claimed* about
  it, so the claim drifted. This is the L-1/L-2/L-3/L-4 defect class one carrier further: an
  instruction file stating a fact the source denies, guarded by nothing.
  **Fixed 2026-12-14 (iteration 53).** The sentence now states the shipped reality (full releases
  since 1.0.0, `prerelease: false` explicit, the guard named) and drops the "when P2.8 ships"
  pending-action clause. Guarded by extending the **existing** `a_tag_publishes_a_full_release_since_1_0_0`
  body — body-only, so no test count moved — with a parser `agents_prerelease_claim` that reads the
  backticked `` `prerelease: X` `` claim (not a whole-file `contains`, so a stray value in prose
  cannot satisfy it), asserts it equals the workflow's parsed value, **and** a negative assertion
  that the stale `when P2.8 ships` sentence is gone. A defect-shaped coverage case feeds the parser
  a sample whose prose contains a decoy `prerealese: false`.
  Mutation-verified in the guarded file, a pair each, restored green after
  (`MUTATE_RUNTIME_READ=AGENTS.md`, harness exit 0 **CAUGHT** both):
  (1) `prerelease: false` → `true` in the claim (the equality half; `diff` named the line);
  (2) re-appending the stale "until 1.0.0 … when P2.8 ships" sentence *alongside* the corrected
  `false` value (the negative-assertion half, proving it is independently load-bearing — an
  equality that still holds because the corrected value sits beside the stale sentence is not
  enough). `diff` confirmed each mutation landed and `git diff --stat` named `AGENTS.md` both times.

- **[x] L-6 (loop infrastructure)** **`PROMPT.md` — the file `run-iteration.sh` injects verbatim as
  every iteration's instruction — named a closed row as "the row you work now" and stated an
  `S`-task completion count three short of the plan's.** As written on 2026-12-15 it said
  *"`P3.7d` is the phase you work now … **D-6 is the row you work now (blocking), then D-7**"*,
  while `IMPLEMENTATION_PLAN.md` marks D-6 and D-7 `[x]`; it also said *"thirteen `[x]`"* for the
  `S`-tasks, where the plan holds fifteen. The count pins guard read this file's **gate numbers**
  and nothing else, so its task pointers could rot for as long as the numbers happened to agree.
  This is the L-1…L-5 class one carrier further, and sharper than a stale count: a stale count
  tells a correct run it is a count change, but a stale *task pointer* tells an iteration to redo
  closed work — and the file it is obeying is the one it cannot choose to distrust.
  **Fixed 2026-12-15 (this iteration).** The phase-status block now states the plan's reality (15
  `[x]`, all eight D-rows named as done, no startable row) and names the three work kinds that
  remain (human hand test, out-of-scope programmes, and defect guards) so the prompt does not have
  to imply a startable row that does not exist. Guarded by
  `the_prompt_does_not_order_work_the_plan_has_closed` in `tests/test_count_pins.rs`, with a
  parser self-test (`the_plan_and_prompt_parsers_read_the_shapes_they_are_given`) that feeds all
  three plan marker shapes and the defect-shaped prompt sentences.
  Three properties, each mutation-verified in the guarded file with the pair restored green
  (`MUTATE_RUNTIME_READ`, harness exit 0 **CAUGHT** each): (1) a named row must be `[ ]` — restoring
  *"D-6 is the row you work now"* killed it; (2) the `S`-count must match — `fifteen` → `thirteen`
  killed it; (3) deleting the sentence is only honest when the phase has no `[ ]` row — adding an
  open `D-8` row with the sentence absent killed it. `cmp -l` confirmed each mutant landed and
  `git diff --stat` named `PROMPT.md` (or the plan) each time.

---

- **[x] L-7 (loop infrastructure)** **`PROMPT.md` and the P3.6a design doc both stated, in the
  present tense, a defect P3.7 had already removed.** The prompt — injected verbatim as every
  iteration's instruction — said *"`EditorPane` still renders eight always-mounted fieldsets —
  1,342 lines across four components — above the viewer, so the page begins ~470 px down at 200%
  zoom"*, and `docs/P3.6a-UX-ARCHITECTURE-DESIGN.md:45` said the same (*"It did **not** convert
  `EditorPane`, which still renders eight fieldsets…"*). The tree denies both: `EditorPane.tsx` is
  503 lines and renders **zero** `<fieldset>`; P3.7.1–P3.7.7 moved all eight settings surfaces into
  the panel host, and `src/App.page-displacement.test.tsx` pins the page to two chrome bands.
  This is the L-1…L-6 class carried further and sharper than a stale count: a stale *count* tells a
  correct run it is a count change; a stale *defect*, in the instruction file, tells an iteration
  that closed work is outstanding and names the wrong pane to protect. L-6 guarded the prompt's
  task *pointer* and its `S`-count; nothing read its description of the tree, so the paragraph that
  explains why P3.7 exists sat three commits past the work that made it false.
  **Fixed 2026-12-15 (iteration 71).** Both files now describe the stack in the past tense and name
  the mounted guard that replaced it (`src/App.page-displacement.test.tsx`); the finding *"A card
  that scrolls is not a launcher"* is kept, because it is the reason the phase existed and not a
  claim about the current tree. Guarded by extending the **existing**
  `the_prompt_does_not_order_work_the_plan_has_closed` body — body-only, so no count moved — with a
  **fourth property**: the tree is asserted first (`EditorPane.tsx` holds no `<fieldset>`, so a real
  reappearance is reported as a defect and not as a grep mismatch), then neither file carries the
  present-tense claim, then both still carry the finding, so the paragraph cannot be removed to
  quiet the guard.
  Three mutations, each in the file the guard reads, each restored green after (runtime-read
  harness, exit 0 **CAUGHT** each; `cmp -l` and `git diff --stat` confirmed each landed in the
  guarded file): (1) `PROMPT.md` `used to render` → `still renders`; (2) the design doc
  `then rendered` → `still renders`; (3) deleting the finding from the design doc (the
  deletion-silencing direction). A fourth, a `<fieldset>` re-added to `EditorPane.tsx`, also
  CAUGHT — the tree-first direction. Both cargo pins (1229/127, 1356/0) and the six count carriers
  unchanged; vitest 442 unchanged.

- **[x] L-8 (loop infrastructure)** **`AGENTS.md` named a file as constructing its own `Pdfium`
  that had been fixed not to, and cited line addresses that no longer existed.** The K20 paragraph
  said *"The **three** files that do construct their own `Pdfium` — `incremental_pdfium.rs:87`,
  `protect_save.rs:109,123` and `redact_pdfium.rs:96,160` —"*. `c71a270` (2026-11-14) removed
  `protect_save.rs`'s constructor to fix the very hang that paragraph is about; the file's own doc
  comment now reads *"This used to build its own `Pdfium::new(...)` here"*, and
  `no_test_holds_the_apps_pdfium_and_builds_another` in the same file **forbids** re-adding one.
  So the rule told every iteration that a file constructs a `Pdfium` that the file's own guard
  would reject. The line addresses had drifted too: `incremental_pdfium.rs:87` and
  `redact_pdfium.rs:96,160` are still correct, but `protect_save.rs:109,123` now points at prose
  about the removed helper. This is the L-1…L-7 class again: an instruction carrier stating a fact
  nothing read. Nothing was wrong with the *code*; the rule file was wrong about it.
  **Fixed 2026-12-15 (iteration 72).** `AGENTS.md` now says **two** files, names them without line
  addresses, and records *why* `protect_save.rs` left the list. Guarded by extending the
  **existing** `no_test_holds_the_apps_pdfium_and_builds_another` body — body-only, so no count
  moved — to hold the rule file's file-name set to the set the function already computed by
  scanning `tests/*.rs` for `Pdfium::new(`. It also rejects a line address in the list, since that
  is the part that drifted, and carries a defect-shaped parser self-test plus a "sentence removed"
  case so silence fails rather than agrees.
  **Four mutations, each restored green after.** Three in `AGENTS.md` (runtime-read harness, exit 0
  **CAUGHT** each): (1) restoring the three-file set, (2) restoring a `:87` line address, (3)
  deleting the constructor-list sentence. One in the *tree* (a third test file given a constructor
  token), which the guard must see because the claim is about the tree — CAUGHT. A mutant that only
  added a *second* constructor inside an already-listed file **SURVIVED**, correctly: the guarded
  property is the set of files, not the number of constructors, so that mutant measured something
  else. `cmp -l` and `git diff --stat` named the guarded file each time. Both cargo pins unchanged;
  vitest unchanged.

- **[x] L-9 (loop infrastructure)** **Three instruction carriers quoted our Fill & Sign label as a
  sentence the product does not ship.** `scripts/ralph/PROMPT.md` (injected verbatim as every
  iteration's instruction), `docs/P3.6a-UX-ARCHITECTURE-DESIGN.md` and the P3.6 notes in this plan
  all said our label stays a sentence with an extra *signature* and without the closing
  *"This is not a digital signature."* — a paraphrase, not the shipped line. `VISUAL_SIGNATURE_LABEL` in
  `src-tauri/src/editor/export.rs`, whose wording ruling Q3 approved **verbatim** (and which
  `the_label_wording_is_the_one_that_was_approved` already pins), reads *"Visual signature — no
  cryptographic weight. This is not a digital signature."* The prompt was therefore ordering each
  iteration — and any hand tester reading the prompt, which is the only file the tester may consult
  — to look for words the page does not carry. Same L-1…L-8 class, one claim shape further: not a
  stale count, defect or file set, but a stale **quotation of user-facing copy**, which is precisely
  the string Q3 forbids paraphrasing.
  **Fixed 2026-12-15 (iteration 73).** All three carriers now quote the approved sentence exactly
  (PROMPT.md line-wraps it; the guard collapses whitespace so wrapping is not a wording test).
  Guarded by a new `the_loop_instruction_carriers_quote_the_approved_signature_label` in
  `tests/test_count_pins.rs`: it parses the literal out of `export.rs`, asserts it equals the
  approved sentence typed independently in the test (so an equality of the constant with itself
  cannot pass), then asserts each carrier contains the approved sentence and **not** the paraphrase.
  Its parser (`visual_signature_label_constant`, decoding `\u{2014}`) and `collapse_ws` carry a
  defect-shaped self-test in `the_plan_and_prompt_parsers_read_the_shapes_they_are_given`.
  **Four mutations, each in a guarded file and each restored green after** (runtime-read harness):
  paraphrase restored in `PROMPT.md` → CAUGHT; in the design doc → CAUGHT; in the plan → CAUGHT; the
  shipped constant itself rewritten to the paraphrase → CAUGHT at the tree-first assertion. One
  attempted plan mutation that reproduced the *committed* text exactly was refused by the harness
  (exit 3, "not modified relative to HEAD") — correctly, because a mutant identical to the tree
  proves, and measures, nothing. Counts moved +1 in both shapes, measured (1230/127 and 1357/0), and
  the Windows floor derived `1357 - 3 - 20 + 3 - 1 = 1336`; all six carriers updated in this commit.

- **[x] L-10 (loop infrastructure)** **`AGENTS.md`'s instruction for reading a red gate was wrong
  about the gate.** The paragraph under "Recorded intermittent: the local gate goes red with no
  failing step" told every iteration *"Every step in `gate.sh` prints its name and exits non-zero
  on failure, so a red with an empty failure slot means the fail came from something outside the
  five named steps"*. Both halves are false, and both were false when the paragraph was written
  (`ff6d8cd`, 2026-11-22):
  * `gate.sh` sets `set -uo pipefail` — **no `set -e`**. Every check is *recorded* as `… ||
    status=1`, the script runs to the end, and returns the accumulated `status`. A failing check
    does not exit; it is remembered.
  * `fail` — which prints the `[ralph] FAILED:` slot a reader greps for — is called from **one**
    place, inside `assert_shape`, covering only the two `cargo test` shapes. So a `cargo fmt
    --check`, `clippy`, `tsc` or `vitest` failure produces exactly the "red with an empty failure
    slot" the paragraph declared could only come from *outside* the named steps.
  * It also said "five named steps"; the gate announces **six** (`144f65c`, 2026-11-01, added
    `cargo fmt --check`, and the paragraph was written afterwards without being re-counted).

  The consequence is not editorial: the same paragraph concludes *"It is not a flake to retry
  past, and it is not a bug to fix"* for that shape. An iteration that believed it would file a
  real fmt/clippy/tsc/vitest failure as the recorded intermittent and re-run until green — the
  behaviour the 2026-11-15 ruling forbids, licensed by a false description of the tool it was
  reading. Same L-1…L-9 class: a committed claim the loop acts on, false against the tree.
  **Fixed 2026-12-15 (iteration 74).** The paragraph now states the recording (`|| status=1`, no
  `set -e`), names `assert_shape` as the sole `[ralph] FAILED:` site, and says an empty slot does
  **not** by itself mean the fail came from outside the six named steps — read the `gate:` line
  above it first. The recorded intermittent itself is untouched (ruling 2026-11-15: recorded, not
  chased); only its explanation is corrected.
  Guarded by a new `the_gate_reading_instruction_matches_how_the_gate_reports_failure` in
  `tests/gate_parity.rs`. It asserts the **tree first** (`recorded >= 4`, `announcing >= 1`, both
  parsed from `gate.sh`), then that the prose names the step count counted from the script (the
  two `cargo test` shapes, fmt, clippy, tsc, vitest = six), then the three mechanical facts
  (`set -e`, `|| status=1`, `assert_shape`), then a **negative** half (the strings `exits non-zero
  on failure` and `the five named steps` must be gone — a correction left beside the defect would
  otherwise satisfy every positive assertion) and a **positive** half (the "no failing step" /
  "does not explain the red" finding must survive, so deleting the paragraph cannot silence it).
  Parsers `gate_failure_shape` and `gate_reading_paragraph` carry a defect-shaped self-test in
  `the_parity_check_reports_what_it_is_given`: a recording script (2 recorded, 1 announcing, a
  commented `log` ignored) and an exiting script (`set -e`, 0 and 0), plus a paragraph sample that
  proves the parser stops at the blank line rather than swallowing the table row that also says
  `no failing step`.
  **Two mutations, each in a guarded file, each restored green after** (runtime-read harness):
  the defect restored in `AGENTS.md` (`6`→`five`, "does not by itself mean"→"means") → CAUGHT; the
  recording removed from four checks in `gate.sh` (six `|| status=1` → two) → CAUGHT. `git diff
  --stat` named the guarded file in both, and `cmp -s` confirmed each restore. Counts moved +1 in
  both shapes, measured (1231/127 and 1358/0); the Windows floor derived `1358 - 3 - 20 + 3 - 1 =
  1337`; all six carriers updated in this commit.

- **[x] L-11 (loop infrastructure)** **`AGENTS.md`'s K20 paragraph understated the crashing
  binary's render surface and quoted a stale estimate as if it were a measurement.** The "One
  hypothesis, checked and dead" paragraph is how the second-`Pdfium` explanation for the Windows
  `STATUS_ACCESS_VIOLATION` stays *checked* rather than assumed. It carried two tree-denied
  claims, both still false at `476ac19`:
  * "its one render (`tests/textedit_gates.rs:1260`) goes through `RenderService::new()`".
    `textedit_gates.rs` has **two** render paths: `RenderService::new()` at `:1260` *and* a direct
    `PdfProvider::render_page_at` at `:596`. The direct one does not pass through
    `RenderService` at all, so "one render" understated the surface an iteration must inspect
    before ruling the hypothesis out — in the paragraph whose whole job is to bound that surface.
    The `:1260` line address was the drifting part, exactly as L-8 found for the companion list.
  * "running ~90 tests that the Linux job never runs". `~90` was the ignored pin at `3d22f5d`;
    it is **127** since D22 (2026-12-11). Being an estimate, it could drift 37 tests without a
    single test noticing — which is what happened.
  Same L-1…L-10 class: a rule file stating a fact the source denies.
  **Fixed 2026-12-15 (iteration 75).** The paragraph now names *both* render paths, drops the line
  address, and states the pinned count (`127`) with a one-line parenthetical distinguishing it from
  the handful of `cfg(windows)` rows Linux does not collect. Guarded by a new
  `the_k20_paragraph_matches_the_crash_it_describes` in `tests/test_count_pins.rs`. It asserts the
  **tree first** (`PdfProvider::render_page_at` appears exactly once, `RenderService::new()` is
  present), slices the paragraph between its own opening marker and `**Still non-blocking` so a
  phrase elsewhere in the file cannot satisfy it, then the negative half (`its one render` gone) and
  the positive halves (both call names present; `textedit_gates` and `second \`Pdfium\`` survive, so
  deletion cannot silence it). The count is an **equality with `PLAIN_IGNORED`**, not a substring,
  so an estimate or a stale number is red. Parser helpers `k20_hypothesis_paragraph` and
  `agents_unrun_count` carry defect-shaped self-tests: `~90` must surface with its tilde, a leading
  article must be skipped to read the numeral, and a missing sentence must be `None`.
  **Three mutations, all in `AGENTS.md` (the guarded file) and all restored green after**
  (runtime-read class): count `127`→`126` → CAUGHT at the count assertion; the "one render" claim
  restored → CAUGHT at the surface assertion; the direct call renamed to `render_cached` →
  CAUGHT at the naming assertion. A layout-only re-wrap of the same words **survived**, proving the
  guard reads facts and not line breaks. `git diff --stat` named `AGENTS.md` in every mutation;
  `cmp -s` confirmed each restore. Counts moved +1 in both shapes, measured (1232/127 and 1359/0);
  the Windows floor derived `1359 - 3 - 20 + 3 - 1 = 1338`; all six carriers updated in this commit.

- **[x] L-12 (loop infrastructure)** **`AGENTS.md`'s K20 third-reproduction paragraph counted the
  test binaries that "finished" beside the one that died — a count the run could not produce.**
  The paragraph read: only *this* binary died "while the other 18 test binaries in the same
  process-tree run finished". Both halves are denied by the tree at the commit it names
  (`27138bc`):
  * **The count is from the wrong row.** `27138bc` carries **49** test executables directly under
    `src-tauri/tests/` (`tests/support/` is a module directory, not a target), so the "others"
    number is 48. Eighteen is the test-file count at `3942c8c` — the **first** reproduction's
    commit, a different row of the same table. The number was carried across rows unmeasured.
  * **"Finished" is unsupportable in principle.** Neither `ci.yml` nor `release-windows.yml`
    passes `--no-fail-fast`, and `cargo test` "will exit after the first executable fails" without
    it. A binary that aborts *fails its executable*, so cargo stops and the targets it had not
    reached never ran. Whatever the log shows, most of them were never started.
  This is worse than a stale count: the sentence was offered as **evidence the fault is
  per-binary**, so a reader narrows a live investigation to one file on a reading the run cannot
  support. Same L-1…L-11 class — an instruction carrier stating a fact the source denies.
  **Fixed 2026-12-15 (iteration 76).** The paragraph now says what the log actually supports (this
  binary died, cargo then stopped), names the flag that would be needed before any such count
  could be quoted, and states the measured 49 executables — no count of survivors. Guarded by a
  new `the_k20_paragraph_does_not_count_binaries_the_run_never_reached` in
  `tests/test_count_pins.rs`. It reads the **whole K20 section** (`k20_section`), not the hypothesis
  paragraph: the first draft sliced only the latter and passed **vacuously**, because the claim
  lived in the *previous* paragraph and the parser returned `None` without reading it. The guard
  asserts its own preconditions (both workflows invoke `cargo test`; the section still carries the
  third-reproduction paragraph), then reads the workflow text with `cargo_test_passes_no_fail_fast`
  so adding the flag fails here and asks for the paragraph to be re-read. Parser helpers carry
  defect-shaped self-tests in both directions: the real sentence → `Some(18)`; the corrected prose
  and a bare "49 test binaries" → `None`; `eighteen` spelled out → `Some(18)`; a plain `cargo test`,
  a YAML comment mentioning the flag, and a continuation-line flag each classified correctly.
  **Two mutations, both in files the guard reads, both restored green after** (runtime-read class):
  the count sentence restored in `AGENTS.md` → CAUGHT at the count assertion; `--no-fail-fast`
  added to `ci.yml`'s `cargo test` → CAUGHT at the premise assertion. `git diff --stat` named the
  mutated file in both, and the restore was confirmed by `git diff --stat` (empty) plus a green
  re-run. Counts moved +1 in both shapes, measured (1233/127 and 1360/0); the Windows floor derived
  `1360 - 3 - 20 + 3 - 1 = 1339`; all six carriers plus the `ci_workflow.rs` copied literal, the
  README, the `ci.yml`/`release-windows.yml` derivations and `PROMPT.md` updated in this commit.

- **[x] L-13 (loop infrastructure)** **`ci.yml`'s Linux test-step comment stated two counts the
  tree denies, directly above an assertion of the real one.** The comment explaining why
  `--include-ignored` is absent read: "the **81** PDFium-gated tests never execute on Linux, and
  running this job with `--include-ignored` yields **26** failures, all `PdfiumUnavailable`". Both
  numbers are false against the tree:
  * **81 vs 127.** The ignored pin asserted thirty lines below in the *same step* is **127**
    (`§ D22`, `-ne 127`). The 81 was measured at `e103c9f` (2026-10-29); five pin moves since
    (`ea814ae` and the D20/D21/D22 rows) left it behind. A reader saw 81 above 127 in one step
    and had no way to tell which was current.
  * **26 vs ~103.** A bare `--include-ignored` with no library does not fail 26 tests. Measured on
    this host (`--no-fail-fast`, `PDFIUM_LIBRARY_PATH=/nonexistent`): **103 failed**, or **107**
    when the variable points at a missing file; every one is a `PDFiumUnavailable` cascade, so
    the *mechanism* (no library) is right while the *number* drifted by ~80. Nothing read it, so
    it drifted exactly as `README.md`'s "367 passed" did before L-2.
  Neither number had a reader. Same L-1…L-12 class — an instruction-shaped comment stating a count
  the tree denies.
  **Fixed 2026-12-15 (iteration 77).** The comment now states the pinned **127** and explains the
  *mechanism* (every gated test would run with no library and fail `PdfiumUnavailable`) instead of
  quoting an unpinned failure count. Guarded by a new
  `the_linux_step_comment_states_the_pin_not_a_drifted_count` in `tests/test_count_pins.rs`:
  `linux_tests_step_comment` slices the `#` block directly above `- name: Tests` (discarding the
  partial line before the marker, the trap the `release-windows.yml` comment guard records),
  `linux_pdfium_gated_count` reads the token before `PDFium-gated tests` and is held equal to
  `PLAIN_IGNORED`, and `linux_unpinned_failure_claim` forbids any `N failures` reading. Parser
  helpers carry defect-shaped self-tests in both directions: the real sentence → `Some(81)` /
  `Some(26)`; the corrected prose → `Some(127)` / `None`; a count-less sentence → `None`.
  **Two mutations, both in `ci.yml` (a file the guard reads), both restored green after**
  (runtime-read class, `MUTATE_RUNTIME_READ=.github/workflows/ci.yml`): the pinned count restored
  to `81` → CAUGHT at the count assertion; a `26 failures` reading re-added alongside the correct
  127 → CAUGHT at the negative assertion (proving it is independently load-bearing). `cmp -l`
  confirmed each mutation landed and `git diff --stat` named `ci.yml` both times. Counts moved +1
  in both shapes, measured (1234/127 and 1361/0); the Windows floor derived
  `1361 - 3 - 20 + 3 - 1 = 1340`.

- **[x] L-14 (loop infrastructure)** **Both *Windows*-side steps explained `--include-ignored`
  with a skip count the tree denies — 79 and 71 against a pin of 127.** L-13 corrected the Linux
  step's comment in `ci.yml`; it did not read the other two steps that make the same kind of
  claim, and both were stale:
  * **`ci.yml`**: "so a plain `cargo test` would skip all **79** of them". The 79 was the ignored
    pin at `50f5682` (2026-10-29, the P2.7.7 walk). Five pin moves later it is **127**. The
    sentence sits in the Windows job — the one whose whole reason to exist is that it *does* run
    those tests — and above an assertion that nothing is left ignored.
  * **`release-windows.yml`**: "without it this step would skip **71** tests". The 71 was the pin
    at `e0fa40e` (the 0.8.1 release commit), two pin moves before D22. This is the release path:
    the file that builds and publishes the installer.
  Neither number had a reader. Same L-1…L-13 class — an instruction-shaped comment stating a count
  the tree denies.
  **The right number is not the pin.** A Windows binary does not carry
  `row1_the_embedded_subset_renders_through_poppler` at all: it is `#[cfg(unix)]` *as well as*
  `#[ignore]`d, so it is absent from the target rather than skipped on it. The honest count is
  therefore **126** — the pin less that one. Stating 127 would have replaced one false number with
  another, in the same sentence.
  **Fixed 2026-12-15 (iteration 78).** Both comments now state **126** and name the `cfg(unix)`
  test that makes it one less than the pin. Guarded by a new
  `the_windows_steps_state_the_skip_count_the_tree_carries` in `tests/test_count_pins.rs`. It reads
  the **tree first**: `ignored_tests_by_platform` walks every `.rs` under `src-tauri/tests` and
  `src-tauri/src`, counts each `#[ignore]`, and classifies it by whether a `cfg(unix)`,
  `cfg(not(windows))` or `cfg(target_os…)` attribute sits beside it — in **either** direction,
  because `embed_acceptance.rs` writes the gate *above* the mark and the other files write it
  below. That total is held equal to `PLAIN_IGNORED` (so a future `#[ignore]` cannot leave these
  comments behind) and the compiled-out count is held at **1** with a message naming the poppler
  render. `step_comment` slices the `#` block above each `- name:` header, discarding the partial
  line first (the mid-line trap this file records twice), and `skipped_test_count` reads the first
  numeral within four tokens of the bare token `skip` — not a substring search, which would match
  the earlier `silently-skipped` in the same block and then read whatever numeral came next.
  Parser coverage in both directions: both observed sentences → `Some(79)` and `Some(71)`; the
  corrected prose → `Some(126)`; a count-less sentence → `None`.
  **Two mutations, each in a guarded file, each restored green after** (runtime-read class):
  `126`→`79` in `ci.yml` → CAUGHT; `126`→`71` in `release-windows.yml` → CAUGHT. Both were re-run
  after the `ci.yml` sentence was reworded (the guarded string moved), and caught again. `cmp -l`
  confirmed each mutation changed bytes and `git diff --stat` named the mutated file; each restore
  was confirmed by `cmp -s` plus a green re-run. Counts moved +1 in both shapes, measured
  (1235/127 and 1362/0); the Windows floor derived `1362 - 3 - 20 + 3 - 1 = 1341`.

- **[x] L-15 (loop infrastructure)** **`docs/P3-GAP-ANALYSIS.md` §1 — "Where the programme stands
  (verified)" — was written at 1.2.1 and never moved.** It is the paragraph an iteration reads to
  orient itself, and every load-bearing claim in it was false against the 1.6.2 tree:
  * "**P3.3 forms** is the next phase … no code is written for it" — `editor/forms.rs` is 2,460
    lines with `list_form_fields`/`fill_form_field`/`save_form_fields` registered; shipped in
    **1.3.0**.
  * "The phase order after it is P3.3a, P3.4, P3.5, P3.6" — P3.3a shipped at `v1.4.0`, P3.4 at
    `v1.5.0`, P3.5 across `v1.6.0`/`v1.6.1` (tags and `docs/RELEASE-NOTES.md`).
  * "**964** plain / **107** ignored, and **1071** with `--include-ignored`; 196 vitest tests in
    15 files" — the pins are 1237/127 and 1364, and the frontend suite is 48 test files.
  * "page **insert** is missing" — `editor::pages::insert_pages` exists and
    `commands::insert_pages` is registered; `combine_documents` is built on it.
  * The K20 sentence was doubly wrong: it said "two timestamped reproductions" and excluded the
    third as "the packaging workflow, not the Rust test suite". `AGENTS.md` carries **three**, and
    the third job is `release-windows.yml`'s *"Build Windows installer"*, which runs `cargo test`.
  The capability matrix echoed the same staleness: §C said AcroForm fill was Missing, §D said the
  signature overlay was Missing, §H said insert/combine/compress/OCR/Prepare Form were Missing,
  and §5 put P3.3 "next; design awaiting sign-off". All were rewritten to the tree.
  **Fixed 2026-12-15 (iteration 79).** Guarded by
  `the_gap_analysis_programme_state_matches_the_tree` plus
  `the_gap_analysis_parsers_read_the_shapes_they_are_given` in `tests/test_count_pins.rs`. The
  guard reads the **tree first** — `editor/forms.rs`, `ocr/mod.rs`, and three `lib.rs` command
  registrations must exist before the absence assertions run, so a genuine regression is reported
  as a defect rather than a grep mismatch. Counts are asserted as equalities with the pins
  (`**1237** plain`, etc.), the frontend size as `**48** vitest test files` from a directory walk
  of `src/**/*.test.{ts,tsx}`, and the reproduction count is **cross-document**: `AGENTS.md`'s
  table rows are counted from the raw section (`k20_section` collapses whitespace, after which no
  line begins with `|`) and compared to the numeral before ` timestamped reproductions`.
  **Three mutations, each in the guarded file, each restored green after** (runtime-read class):
  `1237`→`964` in `docs/P3-GAP-ANALYSIS.md` → CAUGHT; re-inserting "no code is written for it" →
  CAUGHT; `**three**`→`**two**` timestamped reproductions → CAUGHT on the cross-document
  assertion. `git diff --stat` named the doc on all three. Counts moved **+2** in both shapes,
  measured not incremented (1235→1237, 1362→1364); the Windows floor re-derived
  `1364 - 3 - 20 + 3 - 1 = 1343`. **Trap recorded:** a manual `--include-ignored` run without the
  gate's `OCR_EXE` export fails `d21_a_decorated_passport_page_is_searchable` and stops cargo at
  that binary, reporting 979 rather than 1364 — read the count as a measurement only when
  `OCR_EXE` is set as `scripts/ralph/gate.sh` sets it.

- **[x] L-16 (loop infrastructure)** **`docs/P3-PLAN.md` — the programme document every other
  carrier cites — said two shipped, tagged phases had "no code has been written".** Its preamble
  still read *"Design docs written 2026-11-03, awaiting sign-off … Both are **design only — no code
  has been written for either phase**"* about the rename housekeeping and P3.1 annotations. Both
  shipped and were hand-tested on their installers before the tag: the rename at **`v1.0.1`**
  (product name `DocuPro`, `docs/RELEASE-NOTES.md` §1.0.1) and P3.1 at **`v1.1.0`**
  (`editor/annotate.rs`, `editor/xfdf.rs`, `CommentPane.tsx`, §1.1.0). The same block said the
  rename *"remains the first phase"*. §1's rows also still stopped at P3.6, though **P3.7** and
  **P3.8** were ruled on 2026-12-14 and are specified here; and the shipped P3.4 row claimed it
  *"retires `pages::merge` dead code"* while `pub fn merge` is still in `editor/pages.rs` with no
  production caller (which is why the gap analysis records the retirement as outstanding).
  This is the L-1…L-15 class in the file those rows cite for scope and sequencing: a reader told a
  shipped phase is unwritten looks for work that is done, and a scope that ends at P3.6 denies two
  ruled phases.
  **Fixed 2026-12-15 (iteration 80).** The preamble now states the shipped reality and carries a
  *"Where the programme stands"* block naming P3.7 and P3.8; §1 gains their rows; the P3.4 row says
  what actually closed (`insert_pages` + `combine_documents`) and that `pages::merge` is still
  open; and `AGENTS.md`'s pointer reads `(P3.1…P3.8)`. Guarded by
  `the_phase_plan_states_the_programme_that_shipped_and_the_phases_that_were_ruled` plus
  `the_phase_plan_parsers_read_the_shapes_they_are_given` in `tests/test_count_pins.rs`. The guard
  reads the **tree first** (the two annotation modules, `productName`, both release-note sections,
  `pub fn merge`), so a genuine regression is reported as one; it asserts the P3.7/P3.8 rows and
  their naming in the preamble; and it holds `AGENTS.md`'s stated range to §1's last row
  **cross-document**.
  **Four mutations, each in the file the guard reads, each restored green after** (runtime-read,
  harness exit 0 **CAUGHT** each; `git diff --stat` named the guarded file every time):
  (1) re-inserting "no code has been written for either phase" → CAUGHT; (2) deleting the P3.8
  row → CAUGHT; (3) restoring "retires `pages::merge` dead code" to the P3.4 row → CAUGHT;
  (4) narrowing `AGENTS.md` to `(P3.1…P3.7)` → CAUGHT. A fifth, restoring the HEAD text exactly,
  exits **MEASUREMENT ERROR** (the harness compares against HEAD), so the mutant must differ from
  both HEAD and the fix.
  **Trap found and fixed in the guard itself:** the preamble's claims sit inside `>` blocks, and a
  bare whitespace collapse leaves them reading `for > either phase`, so the first version's
  "no code has been written" assertion could never match — a vacuous guard, the exact failure this
  repo has recorded twice. `p3_plan_preamble` now strips line-leading quote markers before
  collapsing, and the parser self-test feeds it a blockquote sample.
  Counts moved **+2** in both shapes, measured not incremented (1237→1239, 1364→1366); the Windows
  floor re-derived `1366 - 3 - 20 + 3 - 1 = 1345`. All six carriers plus the `ci_workflow.rs`
  copied literal, `README.md`, both workflow derivations and `PROMPT.md` moved together.

- **[x] L-17 (loop infrastructure)** **`governed_docs_point_at_symbols_not_line_numbers` tested
  only `.rs:` and `.md:`, so the two other line-number pointers in governed docs had both drifted
  while it stayed green.** `docs/P3.3a-fill-and-sign-DESIGN.md` cited
  `` `src/api/invoke.ts:374` `` as the `getPageTextRuns` invoke; line 374 is now `extractPages`
  (the export is at 500). `docs/P3.2-protect-redact-signatures-DESIGN.md` cited
  `` `Cargo.lock:5230+` `` for the `windows` crate; line 5230 is now a blank line (the package is
  at 5937). Both were correct when written — `git log -S` puts them at `f52fbce` and `579dc52`,
  and at each commit the cited line held the cited symbol — so this is the drift the guard exists
  to catch, hidden in the two extensions it did not scan.
  **Fixed 2026-12-15 (iteration 81).** `line_number_pointer` now matches a declared extension list
  (`.rs .md .ts .tsx .js .jsx .lock .toml .json .yml .yaml .css .sh .py .csv`) and both documents
  cite symbols instead (`getPageTextRuns` and the path). Deliberately **not** matched on any
  `:digits`, because the documents contain `1:1` (a scale), `2026-09-27T00:01:39` (a timestamp) and
  `P2.7.5`/`0.8.0` (versions); a parser that flagged those would fail on correct prose and invite
  its own widening. Guarded by `the_line_number_pointer_parser_reads_the_shapes_it_is_given`,
  which feeds the parser both the pointer shapes *and* the legitimate prose.
  **Two mutations in the guarded files, each restored green after** (runtime-read, harness exit 0
  **CAUGHT** each; `git diff --stat` named the document every time): (1) rewriting the P3.3a
  citation to `` `src/api/invoke.ts:373` `` — a third value, not HEAD's `:374` — → CAUGHT;
  (2) rewriting the P3.2 citation to `` `Cargo.lock:5229` `` → CAUGHT.
  **A third defect surfaced while moving the count pins, and was fixed:** the README guard's
  negative assertion was `!readme.contains("367 passed")`, and `367 passed` is a **substring of
  the correct `1367 passed`**. It passed only while the pinned count was four digits shorter; at
  1240/1367 it failed on the very number it protects. The assertion now names the whole stale
  reading `367 passed, 26 failed`. Mutation-verified by restoring that reading to `README.md`
  (harness exit 0 **CAUGHT**).
  Counts moved **+1** in both shapes, measured not incremented (1239→1240, 1366→1367); the Windows
  floor re-derived `1367 - 3 - 20 + 3 - 1 = 1346`. All six carriers plus the `ci_workflow.rs`
  copied literal, `README.md`, both workflow derivations and `PROMPT.md` moved together.

- **[x] L-18 (loop infrastructure)** **`docs/RELEASE-NOTES.md` had lost its pre-public history migration notice.**
  The notice existed at `bc22a65` (`docs(release-notes): record the pre-public history migration`)
  and explained that the repository's history was rewritten before public release, that the
  brochure fixture was replaced with an empty document-info dictionary, and that all commit
  hashes at and after 2026-10-17 changed so the hashes quoted in the release sections refer to
  the pre-migration graph and are retained as historical record. The post-rewrite commit
  `4b5c08e` dropped that notice while keeping every pre-migration hash, so readers saw citations
  that no longer resolve to ancestors of `HEAD` and tag targets that differ from the quoted
  commit. Restored the notice verbatim before the first version section. Guarded by
  `the_release_notes_disclose_the_pre_public_history_migration` in `tests/release_version.rs`,
  with a placement half that rejects a notice placed after the first version section.
  **Mutation in `docs/RELEASE-NOTES.md` (the file the guard reads):** changing the notice heading
  to `…(removed)` — runtime-read, harness exit 0 **CAUGHT**; restored and re-confirmed green.
  Counts moved **+1** in both shapes, measured not incremented (1240→1241, 1367→1368); the Windows
  floor re-derived `1368 - 3 - 20 + 3 - 1 = 1347`. All six carriers plus the `ci_workflow.rs`
  copied literal, `README.md`, the workflow derivations, `PROMPT.md` and the gap analysis §1
  moved together.

---

## Loop notes for this section

- **The design is the contract.** `docs/P3.6a-UX-ARCHITECTURE-DESIGN.md` records each decision
  with the screenshot behind it. A task that contradicts it is a task to stop on and ask, not to
  reinterpret.
- **Do not adopt Acrobat's Fill & Sign copy.** Design §5.1: its *"read-only certified copy with
  an audit trail"* blurs visual with cryptographic signing, which P3.3a Q2 forbids. The label
  stays *"Visual signature — no cryptographic weight. This is not a digital signature."* — Q3's
  exact wording, quoted from `VISUAL_SIGNATURE_LABEL` rather than paraphrased.
- **Counts are pins.** Adding a test moves them in every place they are stated; the existing
  rule applies unchanged.
- **Reachability is a test, not a reading.** S4.2 is the guard this whole section exists to
  install.
- **The section is COMPLETE pending phase sign-off (iteration 48, 2026-12-14).** Seventeen
  `S`-rows, all resolved: **fifteen `[x]`**, and S5.1/S5.2 delegated `[>` to **P3.8** by the
  2026-12-14 ruling (they need a selectable-text surface, which is a different phase with its own
  design gate). There are **zero `[!]`**. S6.1 landed under ruling option (b) — a pane compose box
  writing a real `note` on the current page, no migration — in iteration 45 (`6b51ea7`). S4.2b
  landed in iteration 47: S4.2's reachability guard was passing with its **card click removed**,
  because it opened the document before clicking and every surface was already mounted; the case
  now returns Home first and asserts the document view is gone, so the click is load-bearing (the
  mutation pair is recorded in the S4.2b row). S4.2c landed in iteration 48: the same vacuity one
  surface-type over — the three `dialog` probes never asserted the dialog was **absent** before
  its trigger, so an always-rendered dialog passed 13/13; each probe now carries a `query` and the
  case asserts absence before the press (pair in the S4.2c row). The earlier note here said
  "sixteen" and, before that, "thirteen `[x]`" and "twelve `[x]`, three `[!]`, halt until S6.1 gets
  a ruling"; each went stale the moment the work it described changed, so they are corrected here
  rather than left to halt a later iteration on a blocker that no longer exists. **No `S`-row is
  startable**; the loop's next work is one of P3.8 (a different programme, out of this loop's
  scope), P2.7.6's installer hand-test, or C-9/U-3 (ruled separate), none of which the P3.6 loop
  may pick up.


---

## P3.18 — Interface review fixes — **all rows `[x]` at 1.16.0 on branch `ui/ux-review-fixes`; awaiting the installer hand test (Q9)**

**Design: `docs/P3.18-UX-REVIEW-FIXES-DESIGN.md` (governed; decisions frozen). Read it before any row.** The eight operator-agreed UI/UX fixes: pane defaults and launchers, action hierarchy, one SVG icon family, focus/contrast/disabled tokens, the decluttered document header, the Comments empty state, Home, and two restrained motion touches. **P3.18.1–P3.18.9 are `[x]` at 1.16.0 on the branch; no row remains startable.** The phase is `[~]` until the user confirms an installer (ruling Q9). The branch is pushed to `origin/ui/ux-review-fixes`; push each green commit. **Never merge to `p2-windows-test`, never tag** — the operator hand-tests the installer first (Q9).

- **[x] P3.18.1 — panes and launchers.** Search closed by default; Ctrl+F and View → Find text open and focus it (restoring hidden side panels); Comments auto-opens only on a document that has annotations (a manual close sticks, new annotations never reopen it); the Library gets a close control and a View-menu toggle; `.editor-actions` wraps. **Landed 2027-01-02** on `ui/ux-review-fixes` (`2c8b6e6`); tests in `src/App.p318.test.tsx`; old-default assertions updated in `App.document-view`, `App.focus-search`, `App.layout`, `App.reachability`, `App.test`.
- **[x] P3.18.2 — action hierarchy.** Save edits is accent-primary (`--on-accent`); Overwrite original stays visible as a danger-outline button after a divider; Save form edits renders only while fills are pending (or saving); Undo/Redo still text (icons land in P3.18.3). **Landed** (`5223e32`); `src/App.p318.test.tsx`, `src/components/FormOverlay.test.tsx`, `src/components/EditorPane.test.tsx`.
- **[x] P3.18.3 — icons.** `src/components/icons.tsx` (inline 24×24 Lucide paths, ISC); glyphs replaced in toolbar, tabs, tool rail, pager chevrons and every close control; Undo/Redo are icon buttons. **Landed** (`7f2c371`); menu button's accessible name is now `Menu` (tests updated).
- **[x] P3.18.4 — accessibility tokens.** Global `:focus-visible` ring; light `--text-muted #5b6472`; `--text-disabled` replaces the opacity wash-out; guarded in `src-tauri/tests/app_css_chrome.rs` (`the_focus_and_disabled_tokens_are_defined`, +1 plain test → the count pins moved: plain **1443**, included **1574**, Linux floor **1443**, Windows floor **1552**; vitest **553 passed in 61 files**). **Landed** (`c421ad2`).
- **[x] P3.18.5 — the document header.** In `ViewerPane`: move the `<dl className="metadata">` (Author/Format/Path) behind a `<details className="doc-details">` whose `<summary>` reads `Details`; the title stays visible. Replace the `<span className="page-indicator">` with one merged pager: the existing prev/next buttons keep their names, and between them an editable `<input type="number" min=1 max={pageCount} aria-label="Page number">` showing `page+1` that calls `setPage(clamped next-1)` plus a ` / {pageCount}` label (when a facing spread is shown, the range text may stay). Remove the `<label className="editor-page-indicator">Page …</label>` from `EditorPane`'s `.editor-actions` and delete its now-unused local override state if nothing else reads it. Keep one zoom control (the existing Zoom select). **Landed 2027-01-02** on `ui/ux-review-fixes`; tests in `src/App.p318.test.tsx`; helpers moved to `Page number` across the `App.*` suites; `EditorPane.test.tsx` retargeted to the visible page; count pins unchanged (vitest **553 passed in 61 files**).
- **[x] P3.18.6 — the Comments empty state.** In `CommentPane`: when `allAnnotations.length === 0`, render the composer and then the empty message (`No comments in this document yet.`) **before** anything else, and hide the whole `.comment-controls` filter block; wrap the XFDF export/import controls in a `<details className="comment-xfdf-menu"><summary>XFDF</summary>…</details>` so they stay reachable with zero or more comments. With comments present the filters render as today. **Landed 2027-01-02** on `ui/ux-review-fixes`; `src/components/CommentPane.test.tsx` (+4 empty-state tests; XFDF tests open the disclosure), `src/App.css`, `docs/UX-DESIGN.md` (§2.2 and §8.2); count pins unchanged (vitest **557 passed in 61 files**).
- **[x] P3.18.7 — Home.** `HomeSurface` takes an `onOpen: () => void` (App passes `handleOpen`): render an `Open PDF…` button in `.home-actions` at the top and inside the empty-state block. Recent rows carry `<IconFileText size={16}/>` (aria-hidden) beside the title, with CSS so the row lays out as icon + text. Extend `src/App.home.test.tsx`; update `src/App.p318.test.tsx` if it renders `HomeSurface` directly. Update `docs/UX-DESIGN.md` (Home). **Landed 2027-01-02** on `ui/ux-review-fixes`; `src/App.home.test.tsx` (+3), `src/components/HomeSurface.tsx`, `src/App.tsx`, `src/App.css`, `docs/UX-DESIGN.md` §3.1; count pins unchanged (vitest **560 passed in 61 files**).
- **[x] P3.18.8 — motion (final behaviour commit, isolated so it can be dropped alone).** In `App.css`: `button { transition: background-color 120ms ease, color 120ms ease; }` and `button:active:not(:disabled) { transform: scale(0.97); }`. Custom menus: `.menu-panel` and `.tool-rail-menu` get `animation: menu-in 150ms cubic-bezier(0.23, 1, 0.32, 1);` with `transform-origin` at the trigger (top left for `.menu-panel`, left top for `.tool-rail-menu`) and `@keyframes menu-in { from { opacity: 0; transform: scale(0.97); } }`. Add `@media (prefers-reduced-motion: reduce)` that removes those animations and the button transition/transform. **No panel-width, page-turn, tab-fade or toast animation.** Add a guard in `src-tauri/tests/app_css_chrome.rs` for the reduced-motion block and the two menu rules (mutation-verify in the guarded file). Update `docs/UX-DESIGN.md` (§motion). **Landed 2027-01-02** on `ui/ux-review-fixes`; `src-tauri/tests/app_css_chrome.rs` (`motion_is_limited_to_button_feedback_and_menu_entrances_and_honours_reduced_motion`, +1 plain test → count pins moved: plain **1444**, included **1575**, Linux floor **1444**, Windows floor **1553**), `src/App.css`, `docs/UX-DESIGN.md` §10; vitest unchanged (**560 passed in 61 files**).
- **[x] P3.18.9 — close-out bookkeeping.** Re-measure both suite shapes and the vitest counts with the gate; move every carrier the gate names (`scripts/ralph/gate.sh`, `src-tauri/tests/test_count_pins.rs`, `.github/workflows/ci.yml`, `.github/workflows/release-windows.yml`, `src-tauri/tests/ci_workflow.rs`, `README.md`, `docs/P3-GAP-ANALYSIS.md`, `scripts/ralph/PROMPT.md`). Update `docs/P3-GAP-ANALYSIS.md` §1 to state P3.18 is built awaiting the hand test (Q9); keep `docs/P3-PLAN.md`'s P3.18 row at `[~]`. **Do not merge, do not tag, do not mark the phase `[x]`.** **Landed 2027-01-02** on `ui/ux-review-fixes`: gate measured plain **1444 passed / 131 ignored**, `--include-ignored` **1575 passed / 0 ignored**, vitest **560 passed in 61 files**; all carriers already agree (no pin moved); `docs/P3-PLAN.md`'s P3.18 row records the nine `[x]` rows and awaits the installer hand test (Q9); `docs/P3-GAP-ANALYSIS.md` §1 states P3.18 built awaiting the hand test. Phase left `[~]`.
