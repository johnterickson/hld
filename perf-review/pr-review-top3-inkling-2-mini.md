# PR review — Top 3: skip cache setup when there are no cache globs

- Model under review: `gufo/inkling-2-mini` (combined review, not a self-review)
- Reviewed: six LOCAL top3 branches, each a single commit on `master` @ `94a6ec6`
- Date: 2026-12-21
- Spec: `perf-review/FINAL-PLAN.md` §4 (Top 3 — Skip cache setup when there are no cache globs)
- Base: `master` @ `94a6ec6`. `src/hld.rs::update_cache` only; pruning/retain, buffers and atomic writes untouched.

All six implementations share the identical source change: an early return in `update_cache` before the
`cache_dir`/`lock_path` creation and locking,

```rust
if paths.is_empty() && !config.clear_cache {
    return Ok(HashMap::new());
}
```

(`paths` == `caches`, the cache-glob-expanded paths passed from `find_file_duplicates`.) That is exactly
what the spec asks: empty digest map, no dir creation, no lock file, no lock, no deserialisation, no
pruning — while `--clear-cache` with no globs falls through to the legacy path and preserves today's
behaviour (creates dir + lock, writes nothing). Every branch documents the limitation in a code comment;
`src/hld.rs` diffs stay confined to this guard + comment (qwen3.8 also adds a `debug!` line).

## Per-branch findings

### qwen4-35b — `perf/top3-skip-empty-cache/qwen4-35b` (05da386)

- **Correctness vs spec:** ✅ matches spec exactly; early return placed before any side effect; legacy path
  preserved for `--clear-cache`. No unrequested changes to other files.
- **Tests (2 new):**
  - `no_cache_setup_without_cache_globs`: seeds a real cache via a `-c` warmup run (20 unique files),
    removes the lock and one cached file, then runs without `-c` asserting no lock file, no
    `debug: reading cache` / `debug: saving updated cache` in stderr, cache still exists, foo/bar deduped
    (same inode). Good — the `reading cache`/`saving updated cache` assertions are indirect but effective
    proxies for "no pruning / no rewrite".
  - `clear_cache_without_cache_globs`: `--clear-cache` with no `-c` asserts cache dir + lock created,
    cache file missing, no saving. ⚠️ weaker than needed: no pre-seeded cache, so "preserves today's
    behaviour" is only checked in the never-seeded case (does not prove a seeded cache is left untouched).
- **Risks:** low; stderr-based pruning detection is indirect (no byte-identical cache assertion).
- **Verdict: accept** (minor test-hardening gap).

### qwen3.8-flash-next — `perf/top3-skip-empty-cache/qwen3.8-flash-next` (527b8a5)

- **Correctness vs spec:** ✅ spec-exact; adds an unrequested `debug!("no cache paths, skipping cache setup")`
  logging line. Harmless but unrequested.
- **Tests (2 new):**
  - `no_cache_paths_skips_cache_setup`: seeds 100-file cache via `-c` run, asserts lock exists after warmup,
    removes lock and all cached files, then runs without `-c` asserting stderr contains
    `skipping cache setup`, contains no `reading cache`/`saving updated cache`, lock still missing, and
    cache file **byte-identical** (`seeded_cache` compared after the run). Strong.
  - `clear_cache_without_cache_paths_behaves_as_before`: seeds via `-c`, removes lock, runs with
    `--clear-cache`, asserts lock exists and cache **byte-identical**; stderr lacks `skipping cache setup`
    and contains `computing digest`. Strong.
- **Risks:** low. No positive-control test (`-c` run still prunes/rewrites) beyond the warmup's own
  `saving updated cache` check.
- **Verdict: accept.**

### inkling-2-mini — `perf/top3-skip-empty-cache/inkling-2-mini` (a40abc9)

- **Correctness vs spec:** ✅ spec-exact; early return before any side effect.
- **Tests (2 new):**
  - `no_cache_glob_skips_cache_setup`: seeds a 200-entry cache via a `-c` run, removes 20 entries as stale,
    removes lock, runs without `-c` asserting no `reading cache`/`saving updated cache`, lock missing, cache
    **byte-identical**. Strong — closest to the spec's "pre-seeded large cache" shape.
  - `clear_cache_without_cache_glob_preserves_behavior`: runs `--clear-cache` with no `-c`, asserts lock
    exists and cache file missing. ⚠️ weak: no pre-seeded cache, so it does not prove a seeded cache is left
    untouched; does not assert stderr absence of `saving updated cache` (it does assert
    `.stderr(...not())` only for `saving`, unseeded). Comparable to qwen4's weak test.
- **Risks:** low; moderate test gap on the clear-cache branch.
- **Verdict: accept** (needs-work minor).

### deepseek-1214 — `perf/top3-skip-empty-cache/deepseek-1214` (a24aa7f)

- **Correctness vs spec:** ✅ spec-exact; early return before any side effect; documents the
  `--clear-cache` limitation in the code comment.
- **Tests (4 new)** — the most complete suite of the six:
  - `no_cache_globs_skips_cache_setup_and_pruning`: pre-seeds a 20,000-entry stale cache (bincode, direct
    file write, explicitly stale paths), runs without `-c`, asserts stderr has `computing digest`, lacks
    `reading cache`/`saving updated cache`, lock missing, cache **byte-identical**, foo/bar deduped.
    Strong — directly exercises the "large cache, no pruning" case.
  - `no_cache_globs_does_not_create_cache_dir_or_lock`: parent dir intentionally missing before the run;
    asserts both dir and lock are absent after the run. Explicit "no side effects" proof.
  - `clear_cache_without_cache_globs_preserves_existing_behaviour`: seeds a stale entry via bincode, asserts
    lock created and cache **byte-identical** after a `--clear-cache` run.
  - `cache_globs_still_prune_and_update_cache`: positive control — a `-c` run reads, prunes the stale entry
    and rewrites the cache; asserts the stale key is gone and the `foo` key present.
- **Risks:** low. Miscellaneous import additions to `tests/tests.rs` (`HashMap`, `PathBuf`) are harmless.
- **Verdict: accept** — strongest overall implementation.

### nemochonk-maya-m — `perf/top3-skip-empty-cache/nemochonk-maya-m` (65fe6e5)

- **Correctness vs spec:** ✅ spec-exact; early return before any side effect.
- **Tests (2 new):**
  - `no_cache_globs_skip_cache_setup`: pre-seeds a 20,000-entry stale cache via bincode, asserts cache
    **byte-identical** and lock missing after a no-`-c` run, foo/bar deduped. Strong on the pruning front.
    ⚠️ missing an assertion that the cache dir itself is not created when the parent is absent
    (deepseek and glimmer cover this; here it can't be observed because the temp dir already exists).
  - `clear_cache_without_cache_globs_preserves_existing_behaviour`: seeds 1 stale entry, asserts lock exists
    and cache **byte-identical**. Good.
- **Risks:** low; no positive-control test for the `-c` path (the warmup-adjacent behavior relies on the
  pre-existing `deduplication_with_cache` / `clear_cache` tests).
- **Verdict: accept.**

### glimmer — `perf/top3-skip-empty-cache/glimmer` (bafdc59)

- **Correctness vs spec:** ✅ spec-exact; early return before any side effect; documents the legacy path
  for `--clear-cache` in the comment.
- **Tests (4 new):**
  - `no_cache_globs_skips_cache_setup`: nested cache path whose parent does not exist; asserts foo/bar
    deduped, cache path missing, lock missing, **parent directory missing entirely** (`!cache_path.parent().unwrap().exists()`),
    stderr lacks `saving updated cache`. Strong no-side-effect proof. ⚠️ does not assert absence of
    `reading cache` in stderr.
  - `no_cache_globs_preserves_preseeded_cache_without_lock_or_pruning`: seeds 20 files via `-c`, deletes one
    cached file and the lock, runs without `-c`, asserts dedup, no lock, cache **byte-identical**, stderr
    shows computed digest of foo and no `saving updated cache`. Strong.
  - `clear_cache_without_cache_globs_preserves_existing_behaviour`: seeds via `-c`, removes lock, runs
    `--clear-cache` with no `-c`, asserts lock exists and cache **byte-identical**. Good.
  - `cache_run_creates_lock_and_cache`: positive control — a `-c` run creates the cache and lock.
- **Risks:** low. 20-file seed (vs 20,000 for deepseek/nemochonk) is smaller but still a real cache.
- **Verdict: accept.**

## Cross-branch comparison

All six branches: pass the full test suite (`cargo test` in each worktree; 14/16 integration tests plus 9 CLI
tests, 0 failures) and satisfy the spec's behavioural requirements. They differ only in test quality.

**What deepseek-1214 and glimmer do that the others miss:**
- Pre-seed a **large** cache (both deepseek _and_ nemochonk use 20,000 stale entries, deepseek explicitly
  via direct bincode; glimmer uses 20 real files) — exercises the pruning cost for real rather than
  asserting the log lines.
- Assert the cache directory is **never created** when the parent is absent (deepseek: missing sentinel
  parent dir; glimmer: nested `nested/` path absent after run). Only deepseek and glimmer cover this.
- Explicit **positive control** verifying that a `-c` run still reads, prunes and rewrites the cache
  (deepseek's `cache_globs_still_prune_and_update_cache`; glimmer's `cache_run_creates_lock_and_cache`;
  and, indirectly, every warmup run).
- `--clear-cache` tests that prove a **seeded** cache is left untouched (byte-identical cache after the
  run) — qwen3.8, deepseek, nemochonk and glimmer do this; qwen4 and inkling only check that the cache file
  is absent and no cache is written.

**Common defects:**
1. **Weak/absent seeded-cache assertion in the `--clear-cache` test.** qwen4-35b and inkling-2-mini do
   not pre-seed the cache or assert byte-identical cache in `clear_cache_without_cache_globs*`, so those
   tests cannot distinguish "preserved" from "never touched".
2. **No README/documentation note** about the `--clear-cache` + no-`-c` limitation beyond in-code comments.
   The spec requires the limitation to be recorded in the branch description — branch prose is outside this
   review's visibility, but nothing in the diff documents it for users.
3. **No branch asserts absence of `path.exists()` pruning directly** — the pruning/touch is only inferred
   via stderr logs and byte-identical cache, which is a reasonable observable but indirect.
4. **qwen3.8-flash-next adds an unrequested `debug!` line** (`no cache paths, skipping cache setup`) —
   harmless but out of spec (spec asks only for the early return).

## Consensus pick

**deepseek-1214 (a24aa7f)** — `perf/top3-skip-empty-cache/deepseek-1214`.

Reasons:
- It is the only implementation that combines a 20,000-entry stale-cache seed, an explicit
  no-parent-dir-created assertion, a positive control for the `-c` path, and byte-identical-cache
  assertions in both the no-`-c` and `--clear-cache` cases — the most complete coverage of the spec's
  "pre-seeded large cache / no lock / no pruning" shape.
- All 4 new tests + 12 existing integration tests + 9 CLI tests pass (16/16, 0 failures).
- The source change is a minimal 7-line comment + guard, identical in shape to the other five, so any
  consensus write-up can be achieved by adopting its test suite unchanged.

Runner-up: **glimmer (bafdc59)** — equally strong four-test coverage and a proper positive control; its
smaller 20-file seed and lack of an explicit `reading cache` absence assertion make it marginally weaker.

## Required adjustments

1. **P1 — adopt deepseek's test triad into the final patch.** Keep the early-return guard as-is; copy
   deepseek's four tests (larging the no-`-c` cache seed is optional), leaving the byte-identical-cache
   assertion in both the no-`-c` and `--clear-cache` tests. Retrofit qwen4-35b and inkling-2-mini the same
   way: pre-seed the cache and assert byte-identical output in their clear-cache tests.
2. **P1 — assert dir-creation absence.** Add a test (or keep deepseek's `no_cache_globs_does_not_create_cache_dir_or_lock`
   / glimmer's nested-parent assertion) that verifies the cache parent directory itself is not created when
   it does not exist before the run. This is the strongest observable of "no cache setup".
3. **P2 — surface the `--clear-cache` limitation in docs.** Add a README or code note documenting that
   `--clear-cache` with no `-c` glob is intentionally a no-op (dir/lock still created, cache untouched),
   and that pruning is not attempted in the no-`-c` path.
4. **P3 — tidy.** Drop or keep the stray `debug!` in qwen3.8-flash-next intentionally (it is not in spec);
   standardise comment style across the five branches.

Note: no branch changes `update_cache`'s pruning, `retain`, buffers or atomic-write logic — correctly
out of scope for this change.
