# Combined Top 3 review — project-maya/nemochonk-maya-m — 2026-12-21

Change: **Skip cache setup when there are no cache globs**. Base: `master` @ `94a6ec6`; all six implementations are local branches. I read `perf-review/FINAL-PLAN.md` §4, inspected every `git diff master...<branch>` and commit description, and did not fetch, push, or edit any branch, worktree, source file, or existing review file.

Validation was run in every worktree: `cargo test`, `cargo fmt --all --check`, and `cargo clippy --all-targets -- -D warnings`. No tests were skipped. All six test suites passed: 1 unit test, 9 CLI tests, and 14 integration tests on qwen4/qwen3.8/inkling/nemochonk, or 16 integration tests on deepseek/glimmer. Clippy passed on all six (the pre-existing redundant `package.homepage` manifest warning remains). Formatting passed on qwen4, qwen3.8, inkling, and nemochonk; it failed on deepseek and glimmer. No benchmark was run by this review.

All six source changes converge on the same guard at the start of `update_cache` (`src/hld.rs`):

```rust
if paths.is_empty() && !config.clear_cache {
    return Ok(HashMap::new());
}
```

`find_file_duplicates` calls `update_cache(config, caches)`, so `paths` is the resolved cache-path list. The guard is therefore before directory creation, lock-file creation, locking, deserialization, and pruning, as required. The `--clear-cache` + empty-cache case falls through to the legacy path, and all six commit descriptions record that limitation. No branch changes pruning/`retain`, buffers, or atomic writes.

## Per-branch findings

### `perf/top3-skip-empty-cache/qwen4-35b` (`05da386`)

- **Correctness vs spec:** Compliant. The early return precedes every cache side effect; `--clear-cache` retains the old path. The source comment and commit description explain the preserved limitation.
- **Test quality:** Two new tests; 14 integration tests pass in total. `no_cache_setup_without_cache_globs` warms a real cache, removes the lock and a cached file, then checks no cache read/save logs, no lock, continued cache existence, and successful deduplication. `clear_cache_without_cache_globs` covers the zero-positional-argument clear case and checks lock creation/cache absence. Formatting and clippy pass.
- **Risks:** The no-cache test does not compare cache bytes, so its pruning evidence is log-based and indirect. The clear-cache test is unseeded and cannot prove that an existing cache remains untouched. There is no explicit missing-parent-directory test or content-level positive pruning control.
- **Verdict:** **accept** — sound implementation with test-hardening gaps.

### `perf/top3-skip-empty-cache/qwen3.8-flash-next` (`527b8a5`)

- **Correctness vs spec:** Compliant. It adds the same guard and preserves the clear-cache path. The extra `debug!("no cache paths, skipping cache setup")` is harmless observability but is beyond the minimal requested change.
- **Test quality:** Two new tests; 14 integration tests pass in total. The no-cache test seeds 100 entries, deletes all cached files, and checks lock absence, no read/save logs, and byte-identical cache content. The clear-cache test uses a seeded cache, checks lock creation and byte identity, and confirms digest computation still occurs. Formatting and clippy pass.
- **Risks:** Tests are coupled to the exact new debug wording, making a harmless log rewording break them. The new no-cache test lacks a direct dedup assertion (the pre-existing suite covers deduplication), and there is no missing-directory or positive dead-entry pruning control.
- **Verdict:** **accept** — decouple the log assertions if this branch is reused.

### `perf/top3-skip-empty-cache/inkling-2-mini` (`a40abc9`)

- **Correctness vs spec:** Compliant and minimal. The guard returns an empty map before setup; the commit description records the clear-cache limitation.
- **Test quality:** Two new tests; 14 integration tests pass in total. The no-cache test seeds 200 entries, deletes 20 cached files, and checks no read/save logs, no lock, and byte-identical cache content. The clear-cache test checks lock creation and cache absence, but starts without a seeded cache. Formatting and clippy pass.
- **Risks:** The clear-cache test does not prove preservation of a pre-existing cache. The no-cache test has no inode/dedup assertion, and there is no missing-parent or positive pruning control. The two separate `.stderr(...)` assertions are also less clear than the repository’s usual predicate chaining.
- **Verdict:** **accept** — minor coverage gaps, no behavioural defect found.

### `perf/top3-skip-empty-cache/deepseek-1214` (`a24aa7f`)

- **Correctness vs spec:** Compliant, with the clearest source comment documenting both the skip and the preserved `--clear-cache` behaviour. The commit description records the limitation.
- **Test quality:** Four new tests and the strongest regression net; 16 integration tests pass in total. It directly seeds 20,000 stale entries with bincode, checks no lock/read/save and byte-identical cache content, proves deduplication still occurs, verifies that a missing cache parent is not created, checks seeded clear-cache preservation, and includes the only content-level positive `-c` pruning control: the updated cache is deserialized and the stale key is removed while the warmed key remains. Clippy passes; `cargo fmt --all --check` fails on import ordering and two test-call layouts.
- **Risks:** The formatting failure blocks the repository’s rustfmt CI job as-is. There is still no direct syscall/`path.exists()` instrumentation or no-`-c` dry-run test, and no benchmark was run here.
- **Verdict:** **needs-work** — formatting only; content is the best base after a mechanical format fix.

### `perf/top3-skip-empty-cache/nemochonk-maya-m` (`65fe6e5`)

- **Correctness vs spec:** Compliant. The bare guard is correctly placed and the commit description records the clear-cache limitation. Unlike several peers, the source has no explanatory comment, which is a maintainability rather than correctness issue.
- **Test quality:** Two new tests; 14 integration tests pass in total. The no-cache test directly seeds 20,000 stale entries and checks byte-identical cache content, lock absence, and deduplication. The clear-cache test uses a seeded cache and zero positional arguments, checking lock creation and byte identity. Formatting and clippy pass.
- **Risks:** It lacks debug-log absence evidence, a missing-directory test, and a positive `-c` pruning control. The clear-cache byte-identity assertion is useful for state preservation, but the legacy clear path does not read the cache, so it is not strong evidence about cache reads. The uncommented guard is easy to misread later.
- **Verdict:** **accept** — adequate core coverage, but thinner than deepseek/glimmer.

### `perf/top3-skip-empty-cache/glimmer` (`bafdc59`)

- **Correctness vs spec:** Compliant. The guard and source comment preserve the legacy clear-cache path, and the commit description records the limitation.
- **Test quality:** Four new tests; 16 integration tests pass in total. Coverage includes a nonexistent nested cache parent (no directory/cache/lock created), a seeded stale cache left byte-identical with deduplication, seeded zero-argument clear-cache preservation, and a normal `-c` lock/cache creation control. Clippy passes; `cargo fmt --all --check` fails on two test-call layouts.
- **Risks:** Formatting blocks rustfmt CI as-is. Its positive `-c` control checks file existence rather than cache contents/pruning, and its large-cache fixture is only 20 entries. The first skip test does not explicitly assert absence of `reading cache`, although the stale-cache byte comparison is useful indirect evidence.
- **Verdict:** **needs-work** — formatting only; strong runner-up after a format fix.

## Cross-branch comparison

**What the best implementation does that others miss:** DeepSeek combines a hermetic 20,000-entry stale-cache fixture, explicit no-parent-directory assertions, byte-identical cache checks, dedup verification, seeded clear-cache coverage, and—most importantly—a positive `-c` test that deserializes the rewritten cache and verifies stale-entry pruning. Glimmer also covers missing directories and inode transitions, but lacks that content-level pruning control. Qwen4, Qwen3.8, Inkling, and NemoChonk provide acceptable but thinner regression nets; Qwen4 and Inkling have the weakest clear-cache preservation evidence.

**Common defects and shared risks:**

1. The guard operates on resolved paths. A `--cache` glob that matches zero files is indistinguishable from no `-c` inside `update_cache`, so it also skips pruning. This follows the literal `caches.is_empty()` spec and is not a branch-specific violation, but no branch documents or tests that empty-match edge case.
2. Plain runs intentionally no longer perform opportunistic stale-cache pruning. That leaves stale entries for a future `-c` run and makes the separate cache-redesign/eviction work important. No branch adds a no-`-c` × `--dry-run` regression test, and none provides performance numbers.
3. Several tests infer “no pruning” from logs or unchanged bytes rather than observing `path.exists()` directly. Those are reasonable observable checks, especially when stale entries would force a rewrite, but they are not direct syscall proof. The repeated test fixtures also create avoidable merge duplication.

## Consensus pick

**Build on `perf/top3-skip-empty-cache/deepseek-1214` (`a24aa7f`), after applying rustfmt.** The source behaviour is effectively unanimous, so test quality and documentation decide the choice. DeepSeek has the most complete spec coverage, especially the only positive cache-content pruning regression test and the explicit missing-directory test. Glimmer is a close runner-up; if a branch must be mergeable without any edit, Qwen4 (`05da386`) is the safest formatting-clean fallback, but it has a weaker test net.

## Required adjustments

1. **P1 — fix the CI formatting blocker first.** On deepseek and glimmer, apply `cargo fmt --all`, commit only the formatting changes, and rerun `cargo fmt --all --check`, clippy, and tests. Do not change the guard or cache semantics while doing this.
2. **P1 — pin the shared edge-case behaviour.** Add a no-`-c` + `--dry-run` test with a pre-seeded stale cache, asserting no lock/directory creation, byte-identical cache content, and unchanged dedup accounting. Also document the zero-match cache-glob behaviour and the fact that plain runs no longer prune stale entries; distinguishing “no glob” from “glob matched nothing” requires a separate interface-level change and is outside Top 3’s permitted scope.
3. **P2 — close assertion gaps when selecting a base.** Retain DeepSeek’s positive pruning control and missing-directory tests. If using another branch instead, add byte-identity coverage to Qwen4, seeded clear-cache coverage to Qwen4/Inkling, dedup assertions to Inkling/Qwen3.8, and a content-level `-c` pruning control to every branch except DeepSeek. Add the explanatory source comment to NemoChonk and avoid coupling Qwen3.8 tests to its new log wording.
4. **P3 — strengthen evidence and maintainability.** Add a benchmark for the intended large-cache win before quoting performance numbers, and factor duplicated cache fixtures into `tests/common` when consolidating the branches. Do not alter pruning/`retain`, buffers, atomic writes, or the preserved `--clear-cache` semantics as part of Top 3.
