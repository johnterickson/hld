# PR Review — Top 3 "Skip cache setup when there are no cache globs"

Reviewer model: `strata/qwen3.8-flash-next` (council member)
Change under review: `perf/top3-skip-empty-cache/*` — six local branches off `master` @ `94a6ec6`
Spec: `perf-review/FINAL-PLAN.md` §4 "Top 3"
Date: 2026-12-21

Method (read-only; no branch, worktree, source, or existing perf-review file was
modified): read the §4 spec, inspected each `git diff master...<branch>` and commit
message, ran `cargo test`, `cargo fmt --all --check` and
`cargo clippy --all-targets -- -D warnings` in all six worktrees, and benchmarked
each branch's `target/debug/hld` against master's with a purpose-built stale-cache
fixture (scratch fixtures live in the session folder, not in the repo).
Transparency: my own model's branch (`527b8a5`) is one of the six; it is judged by
the same criteria as the others.

## Measurements (evidence, common to all six)

Fixture: a genuine 100,000-entry cache (14,344,458 B) built by warming real files
and then deleting them, so every entry is stale; 500 target files (250 duplicate
pairs); cache restored before every run.

| Binary | no-`-c` real run (ms, 5 runs) | lock/dir created | cache file after run | dry-run (ms, 3 runs) | lock in dry-run |
|---|---|---|---|---|---|
| master `94a6ec6` | 334 334 328 336 340 | yes | rewritten to 8 B (all 100k entries pruned) | 335 325 330 | yes |
| qwen4-35b | 12 12 12 11 13 | no | byte-identical | 8 7 6 | no |
| qwen3.8-flash-next | 13 12 13 13 12 | no | byte-identical | 8 7 7 | no |
| inkling-2-mini | 11 13 12 11 12 | no | byte-identical | 7 7 6 | no |
| deepseek-1214 | 12 14 12 12 11 | no | byte-identical | 7 8 7 | no |
| nemochonk-maya-m | 12 12 12 11 13 | no | byte-identical | 7 8 7 | no |
| glimmer | 12 13 11 12 12 | no | byte-identical | 7 8 7 | no |

`strace -c -f` on the same run — master: 111,157 syscalls / 6.23 s, of which
**101,604 `statx` with 100,000 errors** (the `path.exists()` prune scan, 79.5 % of
syscall time) plus the 14 MB deserialize and the cache rewrite. deepseek: 6,844
syscalls / 0.42 s, 1,523 `statx` (glob + metadata phases only). Wall time
334 ms → 12 ms (≈28×) and the whole prune/stat class is gone.

Counter-evidence that matters: with **no cache file at all** (`--cache-path` pointing
at a non-existent dir), master 5 5 5 4 5 ms vs branches 5–6 ms — no measurable win,
only the dir/lock creation disappears. So the benefit is **O(cache entries)**
(stat traffic + deserialize + rewrite per plain run), not a fixed constant win; the
PR text should say that rather than quoting a speed-up.

Test/CI status for all six (measured): `cargo test` passes everywhere — 1 unit + 9
CLI tests + 14 integration tests (qwen4, qwen3.8, inkling, nemochonk) or 16
(deepseek, glimmer). `cargo clippy --all-targets -- -D warnings` clean on all six
(the only warning, `package.homepage is redundant`, exists on master). `cargo fmt
--all --check` **fails on deepseek and glimmer** (CI's `rustfmt` job is required).

All six converge on the same guard at the top of `update_cache` (`src/hld.rs:92`),
which the spec permits because `update_cache` has exactly one caller,
`find_file_duplicates`' `update_cache(config, caches)` (`src/hld.rs:47`):

```rust
if paths.is_empty() && !config.clear_cache {
    return Ok(HashMap::new());
}
```

All six keep `--clear-cache` + no-globs on the untouched legacy path, all six record
that limitation in the commit message, and none touch `retain`/pruning, buffers, or
atomic writes.

## Per-branch findings

### perf/top3-skip-empty-cache/qwen4-35b (05da386, +10)

- **Correctness vs spec:** Compliant. Guard sits before `create_dir_all`,
  `File::create(lock)`, `lock_exclusive`, deserialize and prune; `clear_cache` falls
  through unchanged. The src comment states both the skip and the deliberately
  preserved limitation.
- **Test quality:** Best CI-clean suite. `no_cache_setup_without_cache_globs` warms a
  real cache via `--cache`, deletes the lock *and* one cached file (so any prune
  would force a rewrite), then asserts no `reading cache`/`saving updated cache`, no
  lock, cache still present, and — uniquely among the CI-clean branches — that dedup
  still happens (`1 files` saved + `inos(foo)==inos(bar)`).
  `clear_cache_without_cache_globs` covers the zero-positional-arg `--clear-cache`
  case (lock created, cache file absent).
- **Risks / gaps:** Does not compare cache *bytes* before/after, so a hypothetical
  "read and prune but log nothing" regression would slip past. No assertion that the
  cache dir is left uncreated. `pretty_bytes`-derived expected string matches
  existing test style (tests/tests.rs:63,99) so it is not a new fragility.
- **Verdict:** **accept**.

### perf/top3-skip-empty-cache/qwen3.8-flash-next (527b8a5, +9)

- **Correctness vs spec:** Compliant. Same guard, plus the only functional extra in
  the whole set: `debug!("no cache paths, skipping cache setup")` — cheap
  observability, log-only, debug-level only.
- **Test quality:** Both tests assert **byte-identical** cache content after the
  no-`-c` run (100 cached files deleted first, so pruning would have rewritten),
  lock absence, and the clear-cache test proves the legacy path is still entered (no
  skip message, digest still computed for the FILE arg, cache byte-identical).
  Gap: neither test has a real duplicate pair, so "dedup still links files while the
  cache setup is skipped" is not directly asserted here (it is covered indirectly by
  the pre-existing `deduplication` test, which runs with no `-c` glob). Assertions
  are also coupled to the new debug string, which is a rename hazard.
- **Risks / gaps:** Low. Commit title says "cache paths" where the spec says "cache
  globs" — cosmetic only.
- **Verdict:** **accept**.

### perf/top3-skip-empty-cache/inkling-2-mini (a40abc9, +5)

- **Correctness vs spec:** Compliant and the most minimal src diff (guard +
  2-line comment). `clear_cache` case preserved.
- **Test quality:** Adequate. Warm-up of 200 entries, 20 cached files deleted, then
  asserts no read/save logs, lock absence and byte-identical cache; clear-cache test
  asserts lock created and no cache file. Gaps: no inode/dedup assertion in the
  no-`-c` run (its 200 files are all unique → 0 links), and two separate
  `.stderr(...)` calls instead of the codebase's `.and(...)` chaining.
- **Risks / gaps:** None behavioural; weakest evidence of the six (45–173 lines for
  others, 89 here, but with the fewest distinct claims).
- **Verdict:** **accept**.

### perf/top3-skip-empty-cache/deepseek-1214 (a24aa7f, +7)

- **Correctness vs spec:** Compliant, and the only src comment that names the
  condition in the spec's own terms (`caches.is_empty()`). Limitation recorded.
- **Test quality:** Deepest evidence. `no_cache_globs_skips_cache_setup_and_pruning`
  seeds **20,000 stale entries directly as bincode** (hermetic and fast — no warm-up
  run), asserts digest still computed, no read/save, no lock, byte-identical cache
  and `inos(foo)==inos(bar)`. `no_cache_globs_does_not_create_cache_dir_or_lock`
  proves the parent dir is never created. `cache_globs_still_prune_and_update_cache`
  is the only *positive control anywhere in the six* that deserialises the cache and
  verifies the stale entry was removed and `foo` present. Clear-cache behaviour
  preserved.
- **Risks / gaps:** **Fails `cargo fmt --all --check`** (import `std::path::PathBuf`
  inserted out of rustfmt order between `std::fs::Permissions` and
  `std::os::unix::fs::PermissionsExt`; one multi-line `hld!(...)` call) → CI rustfmt
  job blocks the PR as-is. New test imports also break the file's existing import
  grouping convention.
- **Verdict:** **needs-work** (formatting only; content is the strongest of the six).

### perf/top3-skip-empty-cache/nemochonk-maya-m (65fe6e5, +4)

- **Correctness vs spec:** Compliant. Limitation recorded in the commit message
  (none of the six PR bodies exist yet), but the src has **no comment at all** — the
  guard appears unexplained and the preserved `clear_cache` semantics are invisible
  at the call site.
- **Test quality:** Lean but with two good instincts: 20,000 synthetic stale entries
  and an `inos(foo)==inos(bar)` assertion (dedup survives the skip), plus
  byte-identical cache and lock absence. Clear-cache test runs the realistic
  zero-arg `--clear-cache`. Gaps: no `--log-level debug`, so no log-level evidence
  distinguishing "did not read" from "read but did not write"; no `-c` positive
  control in the new tests.
- **Risks / gaps:** The clear-cache assertion (`cache file unchanged`) is trivially
  true because the legacy clear path never reads the file; it is a weaker check than
  it looks.
- **Verdict:** **accept** (with the comment gap listed as a required adjustment).

### perf/top3-skip-empty-cache/glimmer (bafdc59, +9)

- **Correctness vs spec:** Compliant; comment explicitly notes that `clear_cache`
  falls through to the legacy path.
- **Test quality:** Most *end-to-end* of the six: asserts inode state before and
  after (`assert_ne!` → `assert_eq!`) so dedup is proven to have happened under the
  skip; asserts the nested cache parent dir is never created; asserts a real warmed
  cache stays byte-identical after a no-`-c` dup run with a stale entry present; and
  `cache_run_creates_lock_and_cache` is a clean positive control for the normal `-c`
  path.
- **Risks / gaps:** **Fails `cargo fmt --all --check`** (one `hld!(...)` call that
  rustfmt collapses) → CI rustfmt job blocks it. Its scale fixture is only 20 entries
  (weakest at proving the *performance* motivation), and it omits
  `contains("reading cache").not()` in the key test.
- **Verdict:** **needs-work** (formatting only).

## Cross-branch comparison

**What the best implementations do that the others miss**

- deepseek is the only branch that (a) deserialises the cache to verify the `-c`
  prune path still works, (b) proves the cache *directory* is not created, and
  (c) builds the "large pre-seeded cache" the spec asked for synthetically and
  hermetically (20k entries, no warm-up run). glimmer is the only branch that proves
  the *inode transition* under the skip (before/after `inos`) and also has a
  standalone `-c` positive control. qwen4 is the only CI-clean branch that asserts a
  concrete dedup result (`1 files` saved) under the skip. qwen3.8/inkling/nemochonk/
  deepseek/glimmer assert byte-identity of the cache file; qwen4 does not.
  qwen3.8 alone adds the debug log that makes the skip observable to users and to
  future benchmarks.
- Nobody benchmarked. All six claim the win in prose; none reports a number, and the
  six commit messages read as if the win is unconditional. My measurements show it is
  O(cache size): ~330 ms and 100k failed `statx` removed at 100k entries, ~0 ms at
  zero entries.

**Common defects (all six)**

1. The guard reads `paths.is_empty()` against `update_cache`' parameter, which today
   receives only cache-glob results. Semantics are correct now, but the *meaning* of
   the guard silently changes the moment `update_cache` gains another caller (e.g. a
   future "return the whole live cache" redesign from §1, or a C9 unified pass). Only
   deepseek's comment names the real condition.
2. Zero coverage of the no-`-c` × `--dry-run` combination — which this change also
   alters (measured: master creates dir+lock and spends ~330 ms reading/pruning; the
   six create neither and take ~7 ms). It is a benign, desirable change, but it is
   untested and undocumented everywhere.
3. Nobody records the lost *opportunistic pruning*: with the guard, a plain run no
   longer cleans stale entries. Measured directly — master rewrote the 100k-entry
   stale cache to 8 bytes; all six left all 14,344,458 bytes in place. Cache growth
   is now entirely deferred to a future `-c` run (and to the still-undone eviction
   bound in §3 step 2). Also unrecorded: plain runs no longer create the cache dir,
   so `--cache-path` no longer implies a directory.
4. Test-suite duplication without a shared fixture helper — six near-identical
   40–170-line blocks that will conflict on merge and that none of them factor into
   `tests/common`.

## Consensus pick

**`perf/top3-skip-empty-cache/qwen4-35b` (05da386) — closest to consensus and best
to build on**, because it is the only branch that simultaneously (a) is green in CI
(`cargo test`, `clippy -D warnings`, `fmt`) as-is, (b) contains every element the six
independently converged on (guard before dir/lock/read/prune, `clear_cache`
fall-through, no-lock assertion, cache-file assertion, dedup-still-runs assertion,
`-c` warm-up positive control inside the test), and (c) documents the preserved
limitation in the source *and* the commit message. It is also the branch whose tests
are the least brittle (no new log string to break).

deepseek (20k-entry synthetic fixture + deserialize/verify positive control +
dir-not-created test) and glimmer (inode-transition assertions + `-c` control) have
the deepest tests but are currently **un-mergeable without a `cargo fmt` fix**, so
they are graft sources rather than the base.

Merge recipe: qwen4 src+tests as the base; add deepseek's
`no_cache_globs_does_not_create_cache_dir_or_lock` and
`cache_globs_still_prune_and_update_cache`; add glimmer's before/after `inos`
assertions and its byte-identity check to qwen4's test; add qwen3.8's
`debug!("no cache paths, skipping cache setup")` line; move the shared fixture
construction into `tests/common`.

## Required adjustments (prioritised)

1. **P1 — fix rustfmt on deepseek and glimmer before opening the PR.** Run
   `cargo fmt --all` and commit the result: deepseek needs `use std::path::PathBuf;`
   moved after `use std::os::unix::fs::PermissionsExt;` and its multi-line
   `hld!("--cache-path", cache_path, tmp.child("*.txt"))` collapsed; glimmer needs its
   multi-line `hld!(...)` in `no_cache_globs_skips_cache_setup` collapsed. CI's
   required jobs are `cargo fmt --all --check` and
   `cargo clippy --all-targets -- -D warnings` (`.github/workflows/ci.yml:200,213`).
2. **P2 — add the missing dry-run test** (one per branch, or one in the merged PR):
   `hld --dry-run --cache-path <pre-seeded cache> <files>` with no `-c` → assert no
   lock file, cache file byte-identical, and the same `N files` reported count as
   master (measured identical: "12.75 kB saved in the deduplication of 250 files").
   Today no test in the repo pins this behaviour.
3. **P3 — document the two behavioural side effects in the src comment (and a README
   note if one exists):** (a) plain runs no longer prune stale cache entries —
   measured 14,344,458 B retained where master pruned to 8 B — so the
   eviction/growth work in FINAL-PLAN §3 step 2 must stay scheduled, and (b) plain
   runs no longer create the cache dir. Also state the win honestly: it removes an
   O(entries) stat scan + deserialize + rewrite per plain run (334 ms → 12 ms and
   101,604 → 1,523 `statx` at 100k entries), and is ~0 when no cache file exists.
4. **P4 — make the guard name its intent.** Either hoist the decision into
   `find_file_duplicates` (`if caches.is_empty() && !config.clear_cache`) or rename
   `update_cache`'s parameter `paths` → `cache_paths`, so the condition cannot drift
   when `update_cache` gains a second caller during the §3 step-2 cache redesign.
   One-line change, no behaviour impact.
5. **P5 — close the per-branch assertion gaps** (needed only for the merged suite, in
   one place): byte-identity of the cache file (qwen4), dedup-still-links inode
   assertion (inkling, qwen3.8), an explicit `-c` positive control including cache
   deserialisation (nemochonk, qwen3.8), cache-dir-not-created (qwen4, inkling,
   nemochonk, qwen3.8), and a src comment in nemochonk explaining the guard and the
   preserved `clear_cache` semantics.
6. **P6 — prefer the synthetic large-cache fixture** (deepseek/nemochonk style: write
   20k stale entries as bincode in the test) over warm-up runs for the pruning
   assertions: it is hermetic, ~ms, and it is the fixture that actually demonstrates
   the perf motivation; keep one real warm-up test for format fidelity (glimmer style).
7. **P7 — factor the duplicated fixture code into `tests/common`** and use the
   codebase's `.and(...)` predicate chaining (inkling's two `.stderr(...)` calls) so
   the merged diff is one block rather than six copies.

Not required (do not do): any change to `retain`/pruning, buffers, atomic writes,
`cache_path.parent().unwrap()`, `--clear-cache` semantics, or the non-`-c` cache-trust
question — all out of scope for Top 3 per §4 and §1.
