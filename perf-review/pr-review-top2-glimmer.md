# Top 2 review — honest link accounting + HardLink attribute policy + single stat

Reviewer: Glimmer (`unsloth/glimmer`), council member. Date: 2026-12-21.
Spec: `perf-review/FINAL-PLAN.md` §4 Top 2 (base `master` @ `94a6ec6`).
Scope: `src/hld.rs` `hardlink_deduplicate` / `file_hardlinks` only, plus
README documentation and tests. All six branches are single commits on
`master`; reviewed via `git diff master...<branch>`. `cargo test` was run
in every worktree: **all six pass** (26 tests each; Qwen3.8: 27 with its
extra test). No branch or worktree was modified.

## Per-branch findings

### `perf/top2-link-accounting/qwen4-35b` (24bf414)

- **Correctness vs spec:** Full. Single `fs::metadata` per candidate
  (inode check + attribute restore share it; dry-run takes only the one
  stat it needs for classification). `file_hardlinks` returns
  `(bytes, files)` counted only on the link branch, so already-linked
  and cross-device candidates count zero; `hardlink_deduplicate` sums
  the returns, replacing both `:158` and the unconditional `:201`
  product. HardLink skips `restore_file_attributes`; SymLink/RefLink
  keep it, with the `set_permissions`-follows-symlinks caveat documented
  in code and README. Bytes use the source `metadata.len()`.
- **Test quality:** Strong. Four new tests: already-linked reports 0,
  re-run reports 0, dry-run with a 4-file group where one member is
  already linked (expects exactly 2 would-link, 2× bytes), and an
  attribute test setting distinct modes (0644 vs 0600) and distinct
  mtimes via std `FileTimes`, asserting `mtime` + `mtime_nsec` + mode
  of the source are unchanged. Std-only, no new dependency.
- **Risks:** None found. The dry-run test is the most discriminating of
  the six (mixed group, not two separate groups).
- **Verdict: accept** (closest to Qwen3.8; see consensus).

### `perf/top2-link-accounting/qwen3.8-flash-next` (45a887c)

- **Correctness vs spec:** Full, same shape as Qwen4: one stat per
  candidate, tuple return, HardLink-only restore skip, caller sums the
  returns. One immaterial deviation: bytes are accumulated as
  `link_metadata.len()` (the destination's length) rather than the
  source's; duplicates share a digest so lengths coincide in practice.
- **Test quality:** Best of the six. Five new tests — the only branch
  with both a clean dry-run test *and* a separate
  `dryrun_skips_already_linked` mixed test, plus a 3-file already-linked
  test and a re-run test. Attribute test uses fixed unix timestamps
  (1.6e9 vs 1.7e9) and distinct modes (0600 vs 0644), then asserts
  **both** paths carry the source's mtime/mode after linking.
- **Risks:** Tests use `filetime::` without adding it to
  `[dev-dependencies]`; it passes here only because `filetime` is a
  regular dependency and the integration test happens to resolve it.
  Fragile if the crate is ever moved — add the dev-dependency
  explicitly (as Glimmer did) or switch to std `FileTimes`.
- **Verdict: accept** — consensus pick (see below).

### `perf/top2-link-accounting/inkling-2-mini` (5a5da92)

- **Correctness vs spec:** Full on the source change: single stat,
  tuple return, HardLink restore skip, caller sums returns, docs in
  code and README.
- **Test quality:** Adequate but weakest attribute test. Four new
  tests cover already-linked, re-run, and a mixed dry-run (one pair
  pre-linked, expects 1 would-link). But
  `source_attributes_unchanged_after_hardlink_run` sets **no distinct
  mode or mtime** on either file: the mode assertion is vacuous (both
  files have the default mode) and the mtime assertion only passes by
  creation-time ordering. It would not catch a restore that happened
  to write back an identical mode.
- **Risks:** Attribute-policy regression could slip through; fix by
  giving the destination a distinct mode/mtime, as the other branches do.
- **Verdict: needs-work** (tests only; source is fine).

### `perf/top2-link-accounting/deepseek-1214` (9d65ff1)

- **Correctness vs spec:** Full. Single stat, tuple return, HardLink
  restore skip structured per-strategy inside the match, caller sums
  returns. Doc comment on `restore_file_attributes` itself is a nice
  touch.
- **Test quality:** Good. Four new tests; the dry-run test uses two
  separate groups with different content sizes (100- vs 200-word
  lipsum), which discriminates per-group accounting better than a
  single-group test. Attribute test sets distinct modes and fixed
  timestamps and asserts the destination inherits the source's
  mode/mtime (not just that the source is unchanged).
- **Risks:** Same `filetime` test-dependency fragility as Qwen3.8
  (no `[dev-dependencies]` entry; passes only incidentally).
- **Verdict: accept** (add the dev-dependency for hygiene).

### `perf/top2-link-accounting/nemochonk-maya-m` (264ccf3)

- **Correctness vs spec:** Full functionally: single stat, tuple
  return, HardLink restore skip, caller sums returns.
- **Test quality:** Good. Four new tests (already-linked, re-run,
  mixed dry-run expecting 1 of 3, attribute test with distinct
  modes/fixed timestamps). The attribute test asserts only the
  source's metadata after the run — sufficient given inode equality
  is also asserted, but weaker than asserting both paths.
- **Risks:** Thinnest documentation of the six: no doc comment on
  `file_hardlinks` (the other five all document the counting rule and
  the single-stat rationale), and the README note is the shortest.
  Same `filetime` dev-dependency fragility as Qwen3.8/DeepSeek.
- **Verdict: needs-work** (docs only; source and tests are sound).

### `perf/top2-link-accounting/glimmer` (4506562)

- **Correctness vs spec:** Full. Single stat, tuple return, HardLink
  restore skip, caller sums returns. Bytes computed as
  `metadata.len() * linked` at the end — equivalent to accumulating
  per link. Cleanest dependency hygiene: adds `filetime = "0.2"` to
  `[dev-dependencies]` for its tests.
- **Test quality:** Good. Four new tests: already-linked, re-run,
  dry-run with three unlinked files (expects 2 would-link, asserts
  no inodes changed), and an attribute test with fixed mtimes
  (1e6 vs 2e6) and distinct modes asserting **both** paths keep the
  source's mtime/mode.
- **Risks:** None found. Dry-run test does not mix an already-linked
  member into the group (Qwen4/Qwen3.8 do), so the "skip counts zero"
  path under dry-run is only covered indirectly.
- **Verdict: accept.**

## Cross-branch comparison

**What the best implementations do that others miss**

- Qwen3.8 is the only branch testing dry-run both clean and with an
  already-linked member, and the only one asserting both paths' final
  attributes with fixed timestamps. Qwen4's 4-file mixed dry-run test
  (2 would-link out of 4) is the single sharpest accounting test.
- Glimmer alone adds the `filetime` dev-dependency its tests need;
  Qwen3.8, DeepSeek and NemoChonk rely on incidental resolution of a
  regular dependency.
- Qwen4 alone uses std-only `FileTimes` in tests, avoiding the
  dependency question entirely.
- DeepSeek's per-strategy match structure and doc comment on
  `restore_file_attributes` make the policy easiest to audit.

**Common defects (all six)**

- **No cross-device test anywhere.** The cross-device skip branch
  (`hinode.0 != inode.0`) is untested in every branch; it needs a
  second filesystem (e.g. `/dev/shm` vs `$TMPDIR`) and was presumably
  skipped for that reason, but the spec explicitly lists it.
- **No SymLink/RefLink attribute-restore regression test.** Every
  branch keeps restore for non-HardLink strategies, but none adds a
  test proving the destination's attributes are still restored there;
  they rely on the pre-existing `symlinking` test (which checks only
  the link target, not attributes).
- **Dry-run single-stat is asserted only by inspection.** No test can
  count syscalls; the "no second stat in dry-run" property rests on
  code reading (all six do satisfy it by construction).
- Minor: Qwen3.8 accumulates destination length instead of source
  length for bytes saved; harmless given equal digests, but source
  length is the consistent choice (the other five use it).

## Consensus pick

**`perf/top2-link-accounting/qwen3.8-flash-next` (45a887c)** — the
only branch covering all four spec test bullets with five tests,
including the only dedicated mixed dry-run test and the strongest
attribute assertions (fixed timestamps, both paths). Its source diff
is functionally identical to the other five; the pick rests on test
depth. Qwen4 (24bf414) is a very close second — arguably the better
single dry-run test and std-only fixtures — and would be an equally
defensible base.

## Required adjustments (prioritised)

1. **(All six / before merge)** Add a cross-device accounting test, or
   record why it is deferred: run with one duplicate on a second
   filesystem (e.g. `/dev/shm`) and assert the cross-device member
   counts zero while a same-device duplicate still counts. If no
   second mount exists in CI, gate it with a runtime check rather
   than skipping silently.
2. **(All six / before merge)** Add one SymLink (and, if reflink is
   supported on the test filesystem, RefLink) test asserting the
   destination's mtime/mode are still restored, so the HardLink-only
   skip cannot regress into a blanket skip.
3. **(Qwen3.8, DeepSeek, NemoChonk)** Add `filetime` to
   `[dev-dependencies]` (as Glimmer did) instead of relying on
   incidental resolution; alternatively adopt Qwen4's std `FileTimes`.
4. **(Inkling)** Rewrite `source_attributes_unchanged_after_hardlink_run`
   to set a distinct mode and a fixed, distinct mtime on the
   destination before the run, so the mode assertion is not vacuous.
5. **(NemoChonk)** Add the `file_hardlinks` doc comment (counting
   rule, single-stat rationale, HardLink policy) present in the other
   five branches; assert both paths' attributes in the attribute test.
6. **(Qwen3.8, optional)** Accumulate `metadata.len()` (source) rather
   than `link_metadata.len()` for bytes saved, matching the other
   five branches.
