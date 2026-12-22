# PR Review — Top 3 "Skip cache setup when there are no cache globs"

Reviewer: gufo/qwen4-35b (council member)
Change: `perf/top3-skip-empty-cache/*` (six local branches off master @ 94a6ec6)
Spec: `perf-review/FINAL-PLAN.md` §4 "Top 3"
Date: 2026-12-21

Method: read §4 spec, inspected `git diff master...<branch>` for all six
branches, ran `cargo test` in every worktree (all six: 1 unit + integration +
9 CLI tests, **all pass**; deepseek and glimmer run 16 integration tests, the
others 14). No branch or worktree was modified.

All six implementations converge on the identical three-line guard at the top
of `update_cache`:

```rust
if paths.is_empty() && !config.clear_cache {
    return Ok(HashMap::new());
}
```

This is exactly what the spec permits (globs are resolved to paths in
`main.rs`, so `paths.is_empty()` is the only signal available inside
`update_cache`). The branches differ only in comments, one extra debug log
(qwen3.8), and test depth (45–173 added test lines). All six record the
preserved `--clear-cache`-with-no-globs limitation in the commit message, as
the spec requires. None touch pruning/retain, buffers, or atomic writes.

## Per-branch findings

### perf/top3-skip-empty-cache/qwen4-35b (05da386)

- **Correctness vs spec:** Fully compliant. Guard placed before
  `create_dir_all`/lock/deserialise/prune; `clear_cache` + empty globs falls
  through to the untouched legacy path. Source comment documents both the
  skip and the preserved limitation.
- **Test quality:** Two tests. `no_cache_setup_without_cache_globs` is
  cleverly designed: warms a real cache via `--cache`, deletes the lock and
  one cached file (so any pruning run would be forced to rewrite the cache),
  then asserts a no-`-c` run logs no `reading cache`/`saving updated cache`,
  creates no lock, keeps the cache file, and still deduplicates (inode
  equality). `clear_cache_without_cache_globs` covers the zero-argument
  `--clear-cache` case (lock created, cache file absent) matching today's
  behaviour.
- **Risks:** None identified. No positive regression test that `-c` runs with
  globs still *prune* dead entries (only the pre-existing
  `deduplication_with_cache`/`clear_cache` tests cover `-c` warm/clear), but
  the guard cannot affect that path.
- **Verdict:** **accept**.

### perf/top3-skip-empty-cache/qwen3.8-flash-next (527b8a5)

- **Correctness vs spec:** Compliant. Same guard, plus a new
  `debug!("no cache paths, skipping cache setup")` line — a small log-behaviour
  addition beyond the minimal diff (useful observability, harmless).
- **Test quality:** Two tests, both strong on state assertions: stale cache
  left **byte-identical** after a no-`-c` run (100 cached files deleted, so
  pruning would otherwise rewrite), lock absent, dedup still runs. The
  clear-cache test verifies the legacy path still runs (no skip message, digest
  still computed for the file arg, cache byte-identical). Weakness: both tests
  assert on the exact log strings of the new message
  (`contains("skipping cache setup")` / `.not()`), coupling tests to log
  wording; rewording the debug line breaks the suite.
- **Risks:** Log-message coupling (test fragility), not correctness.
- **Verdict:** **accept** (drop or relax the message coupling if built on).

### perf/top3-skip-empty-cache/inkling-2-mini (a40abc9)

- **Correctness vs spec:** Compliant. Minimal guard with a clear comment;
  `hashmap! {}` matches master's own idiom.
- **Test quality:** Two tests using a realistic warm-up run: seeds a 200-file
  cache, deletes 20 files and the leftover lock, then asserts a no-`-c` run
  leaves the cache **byte-identical**, creates no lock, logs no
  read/save, and dedup still happens. The clear-cache test preserves
  behaviour (lock created, cache file still absent) but passes a file glob
  (`tmp.child("*")`) rather than the zero-argument case; either is valid, but
  it does not cover `--clear-cache` with no file args at all (master's
  `empty_run` test partly covers empty invocations without `--clear-cache`).
- **Risks:** None beyond the coverage gap above.
- **Verdict:** **accept**.

### perf/top3-skip-empty-cache/deepseek-1214 (a24aa7f)

- **Correctness vs spec:** Compliant. Same guard; the comment explicitly
  documents what the preserved `--clear-cache` path does (creates/locks dir
  and lock, reads/rewrites nothing).
- **Test quality:** **Best of the six — four tests.**
  1. `no_cache_globs_skips_cache_setup_and_pruning`: seeds a 20 000-entry
     cache of nonexistent paths directly via bincode, asserts a no-`-c` run
     leaves it byte-identical, creates no lock, logs no `reading cache`/
     `saving updated cache`, still computes digests, and still hardlinks.
  2. `no_cache_globs_does_not_create_cache_dir_or_lock`: cache path under a
     nonexistent nested directory — no directory is created at all.
  3. `clear_cache_without_cache_globs_preserves_existing_behaviour`: seeded
     stale entry survives byte-identically; lock created; no read/save.
  4. `cache_globs_still_prune_and_update_cache`: **the only positive pruning
     regression test across all six branches** — deserialises the updated
     cache and asserts the stale entry is gone and the warmed entry is
     present. This is the test that would catch an over-broad guard.
- **Risks:** None identified.
- **Verdict:** **accept** (best).

### perf/top3-skip-empty-cache/nemochonk-maya-m (65fe6e5)

- **Correctness vs spec:** Compliant, but the thinnest diff: bare guard with
  **no explanatory comment** in the source (the spec's "record the limitation"
  is satisfied only in the commit message, which is acceptable).
- **Test quality:** Two tests, adequate for the spec's stated test list: a
  20 000-entry directly-seeded cache left byte-identical with no lock, and a
  clear-cache preservation test (lock created, cache byte-identical). Missing
  relative to peers: no "cache dir not created" test, no positive pruning
  regression, no lock-created-on-`-c` regression, no digest-computation proof
  on the skip path (it relies on other tests for dedup-still-works).
- **Risks:** Lower regression safety net; the unexplained guard is a small
  maintainability cost.
- **Verdict:** **accept** (weakest test depth; would benefit from deepseek's
  fourth test before merge).

### perf/top3-skip-empty-cache/glimmer (bafdc59)

- **Correctness vs spec:** Compliant. Same guard with a well-worded comment
  explicitly noting the `clear_cache` fall-through preserves behaviour.
- **Test quality:** **Second best — four tests.** (1) nested nonexistent cache
  dir: nothing created, dedup still happens; (2) warm-up-seeded cache left
  **byte-identical** with a deleted seed file (pruning observable), no lock,
  and asserts `computing digest of foo` still occurs; (3) zero-argument
  `--clear-cache` preservation (lock created, warmed cache byte-identical);
  (4) normal `-c` run still creates lock and cache file. Slightly weaker than
  deepseek on the positive-pruning axis (test 4 asserts file existence, not
  updated cache *contents*; no test deserialises and checks a stale entry is
  pruned when globs are present).
- **Risks:** None identified.
- **Verdict:** **accept**.

## Cross-branch comparison

**What the best implementation (deepseek) does that others miss:**

1. A positive regression test that `-c` runs **still prune and rewrite** the
   cache, with content-level assertions (deserialise, stale entry gone, warm
   entry present). The existing suite has no pruning test at all, so this is
   the only guard against a future over-broad skip. glimmer comes closest
   (existence-only); qwen4, qwen3.8, inkling, nemochonk omit it.
2. A "nonexistent nested cache dir is not created" test, proving the win
   (no dir/lock I/O) rather than just its absence in one scenario. glimmer
   has the equivalent; the other four do not.
3. State-level assertions everywhere: byte-identical cache file after the
   no-`-c` run (qwen3.8, inkling, nemochonk, glimmer, deepseek) vs log-only
   absence assertions (qwen4 relies on missing `reading/saving cache` logs —
   sufficient, but byte-comparison is strictly stronger).

**Common defects / shared edge cases (present in all six):**

1. **Glob-that-matches-nothing conflation.** `paths` is the *resolved* glob
   list (`main.rs` runs `glob_to_files` before the call). `--cache 'typo/*'`
   resolves to empty, so the new guard fires and the run silently skips cache
   read/prune — whereas master would still prune dead entries. This is
   inherent to the spec's function-scoped design (indistinguishable from "no
   globs" inside `update_cache` without a signature change), so it is not an
   implementation defect, but **no branch documents or tests it**, and none
   mentions it in the commit message.
2. None adds a dry-run-specific assertion (no-`-c` dry-run now skips cache
   dir creation entirely — an improvement consistent with Top 2's dry-run
   policy, but untested at the branch level; the pre-existing `dryrun` test
   only exercises the `-c` case).
3. No branch updates README/docs; all satisfy the spec by recording the
   limitation in the commit message only.

**Minor per-branch blemishes:** qwen3.8 couples two tests to its new debug
string; nemochonk ships an uncommented guard and the thinnest tests; inkling's
clear-cache test uses file args rather than the zero-arg case.

## Consensus pick

**Build on `perf/top3-skip-empty-cache/deepseek-1214` (a24aa7f).**

Rationale: the source change is effectively unanimous (identical guard), so
the decision rests on the test net and documentation. deepseek has the only
content-level positive pruning regression test, the only directory-creation
test with nested missing paths, byte-identical cache assertions with a 20 000
entry stale corpus, and the most explicit in-code documentation of the
preserved `--clear-cache` semantics. glimmer (bafdc59) is a very close
second and its test suite is nearly equivalent; either would be sound. The
remaining four are acceptable but leave a thinner regression net.

## Required adjustments (prioritised)

1. **Add glimmer's zero-argument `--clear-cache` test** to the deepseek base
   (its clear-cache test passes file args; the no-args case is what most
   users hit after this change). Low effort, closes the last coverage gap
   between the top two.
2. **Document the glob-that-matches-nothing edge case** in the PR description
   (and ideally a code comment on the guard): with the guard in place,
   `--cache <glob resolving to zero files>` behaves like no `--cache` at all
   — no prune, no warm. If the council wants pruning preserved for that case,
   it needs a follow-up that distinguishes "no globs" from "empty match" at
   the `main.rs`/`hardlink_deduplicate` level; that is out of scope here per
   the spec, but must be stated.
3. **Add a dry-run assertion** for the no-`-c` path (dry-run without `-c`
   creates no cache dir/lock), since Top 2's dry-run policy makes cache I/O
   in dry-run a reviewed concern; one extra `hld!` invocation in the existing
   skip test suffices.
4. If any part of qwen3.8's `debug!("no cache paths, skipping cache setup")`
   is carried over, decouple the tests from the exact wording (assert on
   absence of `reading cache`/`saving updated cache` and file state, not on
   the new message).
5. Merge-note: preserve deepseek's in-code comment about the preserved
   `--clear-cache` behaviour verbatim — it is the clearest of the six and
   satisfies the spec's documentation requirement in the code itself.