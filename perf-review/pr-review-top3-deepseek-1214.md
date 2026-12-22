# PR Review — Top 3 "Skip cache setup when there are no cache globs" — project-maya/deepseek-1214-maya-xs, 2026-12-21

Change under review: `perf/top3-skip-empty-cache/*` (six local branches off `master` @ `94a6ec6`)
Spec: `perf-review/FINAL-PLAN.md` §4 "Top 3"
Date: 2026-12-21

Method (read-only; no branch, worktree, source, or existing perf-review file modified): read the
§4 spec, inspected `git diff master...<branch>` and commit messages for all six branches, ran
`cargo test` in every worktree, and ran `cargo fmt --all --check` and
`cargo clippy --all-targets -- -D warnings` in every worktree. Transparency: my own model's branch
(`deepseek-1214`, a24aa7f) is one of the six; it is judged by the same criteria as the others. No
benchmarks were run by me.

All six implementations converge on the identical guard at the top of `update_cache`
(`src/hld.rs:92`), which the spec permits because `update_cache` has exactly one caller,
`find_file_duplicates`' `update_cache(config, caches)` (`src/hld.rs:47`):

```rust
if paths.is_empty() && !config.clear_cache {
    return Ok(HashMap::new());
}
```

All six keep `--clear-cache` + no-globs on the untouched legacy path, all six record that
limitation in the commit message, and none touch `retain`/pruning, buffers, or atomic writes.

Test/CI status measured: `cargo test` passes everywhere — 1 unit + 9 CLI tests + 14 integration
tests (qwen4, qwen3.8, inkling, nemochonk) or 16 (deepseek, glimmer). `cargo clippy --all-targets
-- -D warnings` is clean on all six (the only warning, `package.homepage is redundant`, exists on
master). `cargo fmt --all --check` **fails on deepseek and glimmer** (CI's `rustfmt` job is
required, `.github/workflows/ci.yml`).

## Per-branch findings

### perf/top3-skip-empty-cache/qwen4-35b (05da386, +108)

- **Correctness vs spec:** Compliant. Guard sits before `create_dir_all`, lock creation,
  `lock_exclusive`, deserialise and prune; `clear_cache` falls through unchanged. Source comment
  states both the skip and the deliberately preserved limitation; commit message records it.
- **Test quality:** Two tests. `no_cache_setup_without_cache_globs` warms a real cache via
  `--cache`, deletes the lock and one cached file (so any prune would force a rewrite), then
  asserts no `reading cache`/`saving updated cache` logs, no lock, cache still present, and a
  concrete dedup result (`1 files` saved + `inos(foo)==inos(bar)`). `clear_cache_without_cache_globs`
  covers the zero-positional-arg `--clear-cache` case (lock created, cache file absent).
  Gaps: no byte-identical cache assertion; the clear-cache test is unseeded, so it cannot prove a
  seeded cache is left untouched; no cache-dir-not-created test; no positive pruning control.
- **Risks:** Pruning detection is indirect (log absence rather than byte comparison); clear-cache
  preservation evidence is weak. CI-clean as-is.
- **Verdict:** **accept** (CI-clean and solid core; test gaps listed below).

### perf/top3-skip-empty-cache/qwen3.8-flash-next (527b8a5, +125)

- **Correctness vs spec:** Compliant. Same guard, plus the only functional extra in the set:
  `debug!("no cache paths, skipping cache setup")` — cheap observability, log-only, debug-level
  only, but unrequested by the spec. Comment documents the preserved `--clear-cache` limitation;
  commit message records it.
- **Test quality:** Two tests. `no_cache_paths_skips_cache_setup` seeds a 100-file cache via `-c`,
  removes the lock and all cached files, then asserts the skip message, no `reading cache`/
  `saving updated cache`, lock absent, and cache **byte-identical**. The clear-cache test seeds
  via `-c`, removes the lock, runs `--clear-cache` with a positional file, and asserts lock exists,
  cache byte-identical, no skip message, digest still computed. Gaps: both tests are coupled to
  the exact debug string (`contains("skipping cache setup")` / `.not()`); no positive pruning
  control; no cache-dir-not-created test; no dedup assertion under the skip (covered indirectly by
  the pre-existing `deduplication` test, which runs with no `-c` glob).
- **Risks:** Log-message coupling is a test-fragility hazard; the unrequested debug line is a small
  scope deviation. Commit title says "cache paths" where the spec says "cache globs" — cosmetic.
  CI-clean as-is.
- **Verdict:** **accept** (drop or relax the message coupling if built on).

### perf/top3-skip-empty-cache/inkling-2-mini (a40abc9, +94)

- **Correctness vs spec:** Compliant and the most minimal src diff (guard + 2-line comment).
  `clear_cache` case preserved; commit message records the limitation.
- **Test quality:** Two tests. `no_cache_glob_skips_cache_setup` seeds a 200-entry cache via `-c`,
  deletes 20 cached files and the leftover lock, then asserts no `reading cache`/`saving updated
  cache` logs, lock missing, and cache **byte-identical**. `clear_cache_without_cache_glob_preserves_behavior`
  runs `--clear-cache` with a positional file glob and no pre-seed; asserts lock created and cache
  file missing. Gaps: clear-cache test is unseeded, so it cannot distinguish "preserved" from
  "never touched"; no inode/dedup assertion in the no-`-c` run (its 200 files are unique-sized →
  0 links); two separate `.stderr(...)` calls instead of the codebase's `.and(...)` chaining; no
  cache-dir-not-created test; no positive pruning control.
- **Risks:** Weak clear-cache preservation evidence; no behavioural defect. CI-clean as-is.
- **Verdict:** **accept** (minor test gaps).

### perf/top3-skip-empty-cache/deepseek-1214 (a24aa7f, +156)

- **Correctness vs spec:** Compliant. Guard before any side effect; the comment explicitly names
  the condition in the spec's own terms (`caches.is_empty()`) and documents the preserved
  `--clear-cache` path (creates/locks dir and lock, reads/rewrites nothing). Commit message records
  the limitation. No pruning/retain, buffers or atomic writes touched.
- **Test quality:** **Best of the six — four tests.**
  1. `no_cache_globs_skips_cache_setup_and_pruning`: seeds a 20,000-entry cache of nonexistent
     paths directly via bincode (hermetic, no warm-up run), asserts digest still computed, no
     `reading cache`/`saving updated cache`, lock absent, cache **byte-identical**, and
     `inos(foo)==inos(bar)`.
  2. `no_cache_globs_does_not_create_cache_dir_or_lock`: cache path under a nonexistent nested
     directory; asserts the parent directory and lock are never created.
  3. `clear_cache_without_cache_globs_preserves_existing_behaviour`: seeds a stale entry, asserts
     lock created, cache **byte-identical**, digest computed, no read/save.
  4. `cache_globs_still_prune_and_update_cache`: **the only positive pruning regression test
     across all six branches** — deserialises the updated cache and asserts the stale entry is
     gone and `foo` present. This is the test that would catch an over-broad guard.
- **Risks:** **Fails `cargo fmt --all --check`** (import `std::path::PathBuf` inserted out of
  rustfmt order between `std::fs::Permissions` and `std::os::unix::fs::PermissionsExt`; two
  multi-line `hld!(...)` calls) → CI rustfmt job blocks the PR as-is. Tests otherwise pass (16
  integration) and clippy is clean. No direct instrumentation of `path.exists()` pruning, but
  byte-identity + no read/save logs is strong indirect evidence. No dry-run no-`-c` test.
- **Verdict:** **needs-work** (formatting only; content is the strongest of the six).

### perf/top3-skip-empty-cache/nemochonk-maya-m (65fe6e5, +49)

- **Correctness vs spec:** Compliant. Limitation recorded in the commit message, but the src has
  **no comment at all** — the guard appears unexplained and the preserved `clear_cache` semantics
  are invisible at the call site. No pruning/retain, buffers or atomic writes touched.
- **Test quality:** Two tests. `no_cache_globs_skip_cache_setup` seeds 20,000 stale entries via
  bincode, asserts cache **byte-identical**, lock missing, and `inos(foo)==inos(bar)`; no debug
  log absence assertion. `clear_cache_without_cache_globs_preserves_existing_behaviour` seeds one
  stale entry, runs zero-arg `--clear-cache`, asserts lock exists and cache byte-identical.
  Gaps: no cache-dir-not-created test; no positive pruning control; no `--log-level debug` so no
  log-level evidence distinguishing "did not read" from "read but did not write"; the clear-cache
  byte-identity assertion is trivially true because the legacy clear path never reads the file.
- **Risks:** Unexplained guard is a maintainability cost; thinner regression net. CI-clean as-is.
- **Verdict:** **accept** (weakest test depth; would benefit from deepseek's fourth test and a
  src comment before merge).

### perf/top3-skip-empty-cache/glimmer (bafdc59, +182)

- **Correctness vs spec:** Compliant. Comment explicitly notes that `clear_cache` falls through to
  the legacy path; commit message records the limitation. No pruning/retain, buffers or atomic
  writes touched.
- **Test quality:** **Second best — four tests.** (1) `no_cache_globs_skips_cache_setup` uses a
  nested cache path whose parent does not exist; asserts dedup inode transition, cache/lock/parent
  absent, and no `saving updated cache` log (does not assert absence of `reading cache`). (2)
  `no_cache_globs_preserves_preseeded_cache_without_lock_or_pruning` seeds 20 files via `-c`,
  deletes one cached file and the lock, then asserts dedup, lock absent, cache **byte-identical**,
  no save log and digest computed for `foo`. (3) `clear_cache_without_cache_globs_preserves_existing_behaviour`
  seeds via `-c`, removes the lock, runs zero-arg `--clear-cache`, asserts lock exists, cache
  byte-identical, no save log. (4) `cache_run_creates_lock_and_cache` is a clean positive control
  for the normal `-c` path (existence-only, no content-level prune assertion).
- **Risks:** **Fails `cargo fmt --all --check`** (two multi-line `hld!(...)` calls) → CI rustfmt
  job blocks it. Its scale fixture is only 20 entries (weakest at proving the performance
  motivation), and it omits `contains("reading cache").not()` in the key test. Tests pass (16
  integration) and clippy is clean.
- **Verdict:** **needs-work** (formatting only; strong content).

## Cross-branch comparison

**What the best implementation (deepseek) does that others miss:**

1. A positive regression test that `-c` runs **still prune and rewrite** the cache, with
   content-level assertions (deserialise, stale entry gone, warm entry present). The existing
   suite has no pruning test at all, so this is the only guard against a future over-broad skip.
   glimmer comes closest (existence-only); qwen4, qwen3.8, inkling and nemochonk omit it.
2. A "nonexistent nested cache dir is not created" test, proving the win (no dir/lock I/O) rather
   than just its absence in one scenario. glimmer has the equivalent; the other four do not.
3. A synthetic 20,000-entry stale-cache fixture built hermetically via bincode (nemochonk also
   uses 20,000; glimmer uses 20 real files; qwen4/qwen3.8/inkling use warm-up runs of 20–200
   entries). This actually exercises the O(cache entries) prune cost the spec's "pre-seeded large
   cache" asks for.
4. State-level assertions everywhere: byte-identical cache file after the no-`-c` run (qwen3.8,
   inkling, nemochonk, glimmer, deepseek) vs log-only absence assertions (qwen4 relies on missing
   `reading/saving cache` logs — sufficient, but byte-comparison is strictly stronger).
5. Explicit dedup proof under the skip: qwen4 (`1 files` saved), nemochonk and glimmer
   (`inos(foo)==inos(bar)`), deepseek (`inos(foo)==inos(bar)`); qwen3.8 and inkling omit a direct
   dedup assertion.
6. The only src comment that names the real condition (`caches.is_empty()`) and the preserved
   `--clear-cache` semantics explicitly (deepseek).

**Common defects / shared edge cases (present in all six):**

1. **Glob-that-matches-nothing conflation.** `paths` is the *resolved* glob list (`main.rs` runs
   `glob_to_files` before the call). `--cache 'typo/*'` resolves to empty, so the new guard fires
   and the run silently skips cache read/prune — whereas master would still prune dead entries.
   This is inherent to the spec's function-scoped design (indistinguishable from "no globs" inside
   `update_cache` without a signature change), so it is not an implementation defect, but **no
   branch documents or tests it**, and none mentions it in the commit message.
2. **Lost opportunistic pruning.** With the guard, a plain run no longer cleans stale entries;
   cache growth is deferred entirely to a future `-c` run. All six leave a pre-seeded stale cache
   untouched (intended by the spec, but unrecorded in README/PR prose beyond the commit message).
   The eviction/growth work in FINAL-PLAN §3 step 2 must stay scheduled.
3. **No dry-run-specific assertion.** No branch tests the no-`-c` × `--dry-run` combination,
   which this change also alters (dry-run without `-c` now skips cache dir/lock creation entirely —
   a benign, desirable change consistent with Top 2's dry-run policy, but untested and undocumented
   everywhere).
4. **No README/docs update.** All satisfy the spec by recording the limitation in the commit
   message only; nemochonk additionally lacks an in-code comment.
5. **Test-suite duplication without a shared fixture helper.** Six near-identical 40–170-line
   blocks will conflict on merge and none factor into `tests/common`.
6. **No branch reports benchmark numbers.** All six claim the win in prose; none quantifies it.
   (My review did not benchmark; the win is O(cache entries), not an unconditional constant.)

**Minor per-branch blemishes:** qwen3.8 couples two tests to its new debug string and adds an
unrequested `debug!` line; nemochonk ships an uncommented guard and the thinnest tests; inkling's
clear-cache test uses positional file args rather than the zero-arg case and lacks a dedup
assertion; qwen4's clear-cache test is unseeded; deepseek and glimmer fail rustfmt.

## Consensus pick

**Build on `perf/top3-skip-empty-cache/deepseek-1214` (a24aa7f).**

Rationale: the source change is effectively unanimous (identical guard), so the decision rests on
the test net and documentation. deepseek has the only content-level positive pruning regression
test, the only directory-creation test with nested missing paths, a 20,000-entry synthetic stale
corpus, byte-identical cache assertions in both the no-`-c` and `--clear-cache` cases, a dedup
assertion under the skip, and the most explicit in-code documentation naming `caches.is_empty()`
and the preserved `--clear-cache` semantics. Its only blocker is a mechanical `cargo fmt` fix
(P1 below), which can be applied before merge without changing behaviour.

Runner-up: **glimmer (bafdc59)** — equally strong four-test coverage, inode-transition assertions
and a clean `-c` positive control, but also fails rustfmt, uses a 20-file seed and omits the
`reading cache` absence assertion. If a mergeable-as-is base is required, **qwen4-35b (05da386)**
is the CI-clean fallback, but it lacks byte-identity, seeded clear-cache preservation and a
positive pruning control.

## Required adjustments (prioritised)

1. **P1 — fix rustfmt on deepseek and glimmer before opening the PR.** Run `cargo fmt --all` and
   commit the result: deepseek needs `use std::path::PathBuf;` moved after
   `use std::os::unix::fs::PermissionsExt;` and its two multi-line `hld!(...)` calls collapsed
   (`tests/tests.rs` ~348 and ~424); glimmer needs its two multi-line `hld!(...)` calls collapsed
   (~362 and ~423). CI's required jobs are `cargo fmt --all --check` and
   `cargo clippy --all-targets -- -D warnings`. Clippy is already clean on all six.
2. **P2 — add the missing dry-run test** (one per branch, or one in the merged PR):
   `hld --dry-run --cache-path <pre-seeded cache> <files>` with no `-c` → assert no lock file,
   cache file byte-identical, and the same `N files` reported count as master. Today no test in
   the repo pins this behaviour.
3. **P3 — document the two behavioural side effects in the src comment (and a README/PR note):**
   (a) plain runs no longer prune stale cache entries — cache growth is deferred to a future `-c`
   run, so the eviction bound work in FINAL-PLAN §3 step 2 must stay scheduled; (b) plain runs no
   longer create the cache dir. Also state the win honestly: it removes an O(cache entries) stat
   scan + deserialise + rewrite per plain run, and is ~0 when no cache file exists. Document the
   glob-that-matches-nothing conflation (`--cache <glob resolving to zero files>` behaves like no
   `--cache` at all) in the PR description and ideally a code comment; if pruning should be
   preserved for that case, it needs a follow-up distinguishing "no globs" from "empty match" at
   the `main.rs`/`hardlink_deduplicate` level (out of scope here per the spec).
4. **P4 — make the guard name its intent.** Either hoist the decision into
   `find_file_duplicates` (`if caches.is_empty() && !config.clear_cache`) or rename
   `update_cache`'s parameter `paths` → `cache_paths`, so the condition cannot drift when
   `update_cache` gains a second caller during the §3 step-2 cache redesign. One-line change, no
   behaviour impact.
5. **P5 — close the per-branch assertion gaps in the merged suite** (one place): byte-identity of
   the cache file (qwen4), dedup-still-links inode assertion (inkling, qwen3.8), cache-dir-not-created
   (qwen4, inkling, nemochonk, qwen3.8), explicit `-c` positive control including cache
   deserialisation (qwen4, qwen3.8, inkling, nemochonk), a src comment in nemochonk explaining the
   guard and the preserved `clear_cache` semantics, and decouple qwen3.8's tests from its debug
   wording if that line is carried over.
6. **P6 — prefer the synthetic large-cache fixture** (deepseek/nemochonk style: write 20,000 stale
   entries as bincode in the test) over warm-up runs for the pruning assertions: it is hermetic,
   fast, and the fixture that actually demonstrates the perf motivation; keep one real warm-up
   test for format fidelity (glimmer/qwen3.8 style).
7. **P7 — factor the duplicated fixture code into `tests/common`** and use the codebase's
   `.and(...)` predicate chaining (inkling's two `.stderr(...)` calls) so the merged diff is one
   block rather than six copies.

Not required (do not do): any change to `retain`/pruning, buffers, atomic writes,
`cache_path.parent().unwrap()`, `--clear-cache` semantics, or the non-`-c` cache-trust question —
all out of scope for Top 3 per §4 and §1.
