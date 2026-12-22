# Top 3 review — skip cache setup when there are no cache globs (Glimmer, combined review)

Date: 2026-12-21. Reviewer: Glimmer (`unsloth/glimmer`), council member.
Spec: `perf-review/FINAL-PLAN.md` §4, Top 3 — `src/hld.rs`
`find_file_duplicates` / `update_cache` only. Base: `master` @ `94a6ec6`.
All six implementations reviewed on local branches/worktrees only
(pushes to `johnterickson` failed on auth; no fetch/push attempted).
No branch, worktree, source, or existing `perf-review` file was modified.

All six diffs were inspected with `git diff master...<branch>` and
`cargo test` was run in every worktree: **all six pass** (12 pre-existing
integration tests + new tests, plus 9 CLI tests; e.g. 16 passed for the
four-test branches, 14 for the two-test branches). Worktrees were clean
afterwards (`target/` is ignored).

## Per-branch findings

### perf/top3-skip-empty-cache/qwen4-35b — `05da386`

- **Correctness vs spec:** Correct. Guard at the top of `update_cache`:
  `if paths.is_empty() && !config.clear_cache { return Ok(HashMap::new()); }`
  — `paths` is `caches` at the call site (`src/hld.rs:66` on master), so
  this returns before `create_dir_all`, lock creation/locking,
  deserialisation and the `path.exists()` prune. `--clear-cache` with no
  globs falls through unchanged. No pruning/buffer/atomic-write changes.
  Comment in code and commit message both record the `--clear-cache`
  limitation.
- **Test quality:** Two tests. The main test seeds a 20-entry cache via a
  warm-up run, deletes a cached file, then asserts a no-`-c` run creates
  no lock, logs neither `reading cache` nor `saving updated cache`, and
  still deduplicates. Adequate, but it never asserts the cache file is
  byte-identical — pruning is detected only via the missing
  `saving updated cache` log line. The `--clear-cache` test uses a fresh,
  unseeded cache dir, so it proves a lock is created but not that a
  pre-existing cache file survives untouched.
- **Risks:** Low. Log-based assertions are indirect; a future change that
  pruned silently would slip past the main test.
- **Verdict: accept** (minor test gaps, no correctness issue).

### perf/top3-skip-empty-cache/qwen3.8-flash-next — `527b8a5`

- **Correctness vs spec:** Correct — same guard shape as above, plus a
  `debug!("no cache paths, skipping cache setup")`. Fall-through for
  `--clear-cache` preserved; limitation recorded in the commit message.
- **Test quality:** Two tests, both strong on the core claim: a 100-entry
  cache with all cached files deleted is asserted byte-identical after a
  no-`-c` run (no lock, no read/save logs); the `--clear-cache` test uses
  a pre-seeded cache and asserts byte-identity plus lock creation.
  No nonexistent-parent-dir test (cache-dir creation is not directly
  asserted).
- **Risks:** Low. The only unique risk is self-coupling: the main test
  asserts the branch's own new `skipping cache setup` debug string, so
  removing/renaming that log breaks the test even though behaviour is
  unchanged. Cosmetic, not a defect in this branch.
- **Verdict: accept.**

### perf/top3-skip-empty-cache/inkling-2-mini — `a40abc9`

- **Correctness vs spec:** Correct. Guard returns `Ok(hashmap! {})` under
  the same condition; `--clear-cache` fall-through preserved; limitation
  recorded in the commit message.
- **Test quality:** Two tests. Main test is good: 200-entry warm-up cache,
  20 entries made stale, byte-identity and lock absence asserted after a
  no-`-c` run. Weakest `--clear-cache` test of the six: no pre-seeded
  cache, so it only asserts a lock appears and no cache file is written —
  it does not prove an existing cache survives `--clear-cache` with no
  globs. No nonexistent-parent-dir test.
- **Risks:** Low.
- **Verdict: needs-work** — strengthen the `--clear-cache` test with a
  pre-seeded cache and a byte-identity assertion (the other branches
  show the pattern).

### perf/top3-skip-empty-cache/deepseek-1214 — `a24aa7f`

- **Correctness vs spec:** Correct. Same guard; comment states the
  `--clear-cache` preservation; commit message records the limitation.
- **Test quality:** Best of the six — four tests, all passing:
  1. 20,000 synthetic stale entries serialised directly with
     `bincode` (no warm-up cost), byte-identity + no lock + no
     read/save logs + dedup still works — the most direct test of the
     spec's "pre-seeded large cache, no pruning" requirement;
  2. nonexistent cache parent dir is not created (unique to this branch
     and Glimmer's);
  3. `--clear-cache` with a pre-seeded cache: lock created, cache
     byte-identical;
  4. normal `-c` run still prunes and updates: the resulting cache is
     deserialised and asserted to drop the stale entry and gain the new
     one — the only test that verifies the *unchanged* path's behaviour
     beyond existence.
- **Risks:** Low. Two nits: integration tests now use `bincode`/`blake3`
  directly (regular dependencies — compiles fine, slightly less
  end-to-end than warm-up seeding), and `cargo fmt --check` reports
  import-ordering/macro-formatting diffs in `tests/tests.rs`.
- **Verdict: accept** (best test suite; run `cargo fmt` before landing).

### perf/top3-skip-empty-cache/nemochonk-maya-m — `65fe6e5`

- **Correctness vs spec:** Correct guard and fall-through. Smallest diff
  (4 lines of `src`).
- **Test quality:** Two tests. Main test is genuinely strong on the core
  claim: 20,000-entry synthetic pre-seed, byte-identity, lock absence,
  dedup — but it runs without `--log-level debug`, so there is no
  read/save-log assertion (byte-identity covers the observable effect,
  so this is acceptable). `--clear-cache` test is pre-seeded and
  byte-identity-checked. Missing: nonexistent-parent-dir test and any
  normal-`-c` regression test beyond the pre-existing suite.
- **Risks:** Low for behaviour; the `src` guard has **no comment at all**,
  unlike every other branch — the `--clear-cache` limitation is only in
  the commit message.
- **Verdict: needs-work** — add a comment at the guard (as in the other
  five) and a nonexistent-parent-dir test.

### perf/top3-skip-empty-cache/glimmer — `bafdc59`

- **Correctness vs spec:** Correct. Same guard; comment and commit
  message record the `--clear-cache` limitation.
- **Test quality:** Four tests, all passing, seeded via real warm-up
  runs (more end-to-end than DeepSeek's direct serialisation): nested
  nonexistent cache parent not created; pre-seeded cache with a dead
  entry byte-identical and lock absent after a no-`-c` run (digest
  computed, dedup verified); `--clear-cache` with a warmed cache
  byte-identical with lock recreated; normal `-c` run creates lock and
  cache. The normal-`-c` test asserts existence only — it does not
  verify pruning/update, which DeepSeek's fourth test does.
- **Risks:** Low. `cargo fmt --check` reports a formatting diff in
  `tests/tests.rs`.
- **Verdict: accept** (second-best test suite; run `cargo fmt`).

## Cross-branch comparison

- **The `src/hld.rs` change is identical in substance in all six:**
  a four-line early return in `update_cache` under
  `paths.is_empty() && !config.clear_cache`. There is no correctness
  divergence to adjudicate — the choice is purely about tests and
  documentation.
- **What the best implementations do that others miss:**
  - DeepSeek is the only branch that deserialises the cache after a
    normal `-c` run and asserts pruning + insertion actually happened
    (guards the "normal runs behave as before" requirement at the
    data level, not just via log lines).
  - DeepSeek and Glimmer are the only ones to test that a nonexistent
    cache *parent directory* is not created — the spec's "without
    creating the cache dir" clause is otherwise only implicitly covered.
  - DeepSeek and NemoChonk seed 20,000 stale entries directly, testing
    the large-cache case without a warm-up run; the warm-up-based
    branches (20–200 entries) prove the same property less directly.
  - Qwen3.8's added debug log makes the skip observable; no other branch
    logs it.
- **Common defects / gaps (all six):**
  1. No test uses a *corrupt* pre-seeded cache file with no `-c` globs.
     The guard returns before deserialisation, so such a run should
     succeed and leave the file untouched — an untested, spec-adjacent
     consequence of the change.
  2. No branch tests `--dry-run` combined with no `-c` globs (harmless:
     `dry_run` is not part of the guard, and the pre-existing dry-run
     test still passes everywhere).
  3. The `--clear-cache` limitation is recorded only in commit messages
     (and, for five branches, a code comment) — none documents it in the
     README; that is consistent with the spec ("record in the branch
     description"), but the final landing should keep it in the PR body.
  4. `cargo fmt --check` is not clean on at least the DeepSeek and
     Glimmer branches (test-file formatting only).

## Consensus pick

**`perf/top3-skip-empty-cache/deepseek-1214` (`a24aa7f`)** — build on
this branch. Its `src` change is the same correct guard as everyone
else's, but its test suite is the only one that covers every spec
bullet at the data level: large pre-seeded stale cache left
byte-identical, no cache-dir/lock creation, `--clear-cache` fall-through
preserved against a pre-seeded cache, and a normal `-c` run still
pruning/updating. Glimmer's branch is a close second (warm-up seeding is
more end-to-end); DeepSeek's direct-serialisation seeding is faster and
more targeted, and its fourth test closes the one gap in Glimmer's
suite. No branch needs to be rejected; the other four are acceptable
fallbacks after the noted test/comment fixes.

## Required adjustments (prioritised)

1. **Land DeepSeek's branch after `cargo fmt`** — fix the
   `tests/tests.rs` import-ordering and macro-formatting diffs reported
   by `cargo fmt --check`; re-run `cargo test` (all 16 integration +
   9 CLI tests currently pass).
2. **Add one corrupt-cache test** (no branch has it): pre-seed a
   non-deserialisable cache file, run with no `-c` globs, assert success,
   no lock file, and the corrupt file byte-identical. This pins down
   that the guard returns before deserialisation.
3. **Keep the `--clear-cache` limitation in the landing PR body** and
   the code comment — do not "fix" the no-glob `--clear-cache` no-op in
   this change (out of scope per spec; separate C7 work).
4. If a non-DeepSeek branch is ever used instead: port the
   nonexistent-parent-dir test (missing in Qwen4, Qwen3.8, Inkling,
   NemoChonk) and the pre-seeded `--clear-cache` byte-identity test
   (missing in Qwen4 and Inkling); add the missing guard comment on
   NemoChonk.
