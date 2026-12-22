# Combined Top 1 review — project-maya/nemochonk-maya-m — size+inode pre-filter — 2026-12-21

Scope: `perf-review/FINAL-PLAN.md` §4, “Top 1 — Hash only size-colliding,
distinct-inode candidates”, on `master` @ `94a6ec6`. All six implementations
are local branches; each diff was inspected with `git diff master...<branch>`.
No branch, worktree, source, or pre-existing `perf-review` file was modified.

Validation performed in every worktree:

- `cargo test`: all six passed; no branch was skipped. Totals including the
  unit and CLI suites were Qwen4 25, Qwen3.8 24, Inkling 25, DeepSeek 25,
  NemoChonk 24, and Glimmer 27 tests.
- `cargo fmt --all --check`: failed on Qwen4, Qwen3.8, Inkling, and DeepSeek;
  passed on NemoChonk and Glimmer.
- `cargo clippy --all-targets -- -D warnings`: passed on Qwen4, Qwen3.8,
  Inkling, NemoChonk, and Glimmer; DeepSeek failed at `src/hld.rs:68`
  (`or_insert_with(Vec::new)` should be `or_default()`).
- The only manifest warning was the pre-existing redundant `homepage` warning.

## Per-branch findings

### `perf/top1-size-inode/qwen4-35b` (`ca922d1`, `/home/john/hld-perf/top1-qwen4`)

- **Correctness vs spec:** Conforms. `group_of_ino`, `group_sizes`, and
  `group_paths` retain first-occurrence inode groups; `size_ino_count` counts
  distinct inode groups rather than paths. Candidates are filtered at `>= 2`
  before either cache reuse or hashing, the representative is `group[0]`, and
  cache lookup is scoped to the group. The final merge iterates `path_inos`,
  preserving `chain(caches, paths)` order and `dup[0]`. `update_cache` is
  untouched, including its cache-warming exemption. Empty-file filtering and
  errors from candidate metadata/digests remain intact.
- **Test quality:** Three new tests cover a unique-size corpus, a duplicate
  pair with a unique-size decoy, and a hardlink farm. The decoy test is useful;
  the farm test checks the representative and siblings but not exact digest
  counts or the final outcome for the second inode. Missing farm-alone,
  same-size/different-content, interleaved-order, and cache-plus-farm cases.
- **Risks/checks:** Low implementation risk. `cargo test` passed (25 tests)
  and Clippy passed, but rustfmt fails in `tests/tests.rs`, so the branch is
  not CI-ready as committed.
- **Verdict:** **accept** for the core implementation; **needs-work** before
  merge for formatting and test hardening.

### `perf/top1-size-inode/qwen3.8-flash-next` (`0a55675`, `/home/john/hld-perf/top1-qwen3.8`)

- **Correctness vs spec:** Conforms. `ino_groups` and `size_groups` implement
  `(dev,ino)` grouping and distinct-inode size counting; only size groups with
  at least two inodes are mapped. Cache lookup is per inode group, with
  `group[0]` as the fallback representative. The final merge iterates
  `path_inos`, so output order and `dup[0]` are preserved. Candidate iteration
  through HashMaps is nondeterministic, but independent groups make that
  harmless to the result. `update_cache` is unchanged; no prefix hashing was
  introduced.
- **Test quality:** Two new tests, with strong exact-count digest assertions,
  negative assertions for hardlink siblings, a hardlink log assertion, and a
  final inode check. Missing a mixed unique-size decoy, farm-alone,
  same-size/different-content, ordering, and cache-interaction coverage.
- **Risks/checks:** Low implementation risk, though two HashMaps are more
  allocation-heavy than the Vec-index variants. `cargo test` passed (24 tests)
  and Clippy passed; rustfmt fails in `tests/tests.rs`.
- **Verdict:** **accept** for the core implementation; **needs-work** before
  merge for formatting and broader edge tests.

### `perf/top1-size-inode/inkling-2-mini` (`f93b526`, `/home/john/hld-perf/top1-inkling`)

- **Correctness vs spec:** Conforms. The `group_idx` map plus parallel group
  vectors preserve first occurrence; `size_count` counts distinct inodes and
  `colliding` is computed before hashing/cache reuse. The representative and
  cache behavior match the spec, and the final `path_inos` merge preserves
  chain order. `update_cache`, empty-file exclusion, and candidate error
  propagation are unchanged.
- **Test quality:** Three new tests cover unique sizes, a duplicate pair, and
  a hardlink farm with digest and final-inode assertions. The farm test also
  checks the current byte/file accounting. That is consistent with Top 1 not
  changing accounting, but it couples the test to Top 2’s later honest-link
  accounting change. Missing a decoy in the pair test, farm-alone,
  same-size/different-content, ordering, and cache-specific cases.
- **Risks/checks:** The multi-vector `entry().or_insert_with()` construction is
  correct but denser than necessary. `cargo test` passed (25 tests) and
  Clippy passed; rustfmt fails in `tests/tests.rs`.
- **Verdict:** **accept** for the core implementation; **needs-work** before
  merge for formatting and test cleanup.

### `perf/top1-size-inode/deepseek-1214` (`02487a8`, `/home/john/hld-perf/top1-deepseek`)

- **Correctness vs spec:** **Not conformant as written.** The inode grouping
  and distinct-inode size counts are present, and `update_cache` is untouched,
  but the cache lookup runs before the size-collision check. A cached digest
  therefore returns `Some` for a unique-size inode group. In particular, a
  `-c` path that is one member of an otherwise unique-size hardlink farm can
  make the whole farm appear in a duplicate vector: the farm has multiple
  paths but only one distinct inode. `file_hardlinks` may skip the actual
  link while `hardlink_deduplicate` still reports bytes/files as deduplicated.
  This defeats the size+inode pre-filter. The merge also expands paths
  group-by-group over `inode_order`, rather than iterating `path_inos`; for
  interleaved paths `[A1, B1, A2]`, it can emit `[A1, A2, B1]`. `dup[0]` remains
  the first path, but `dup[1..]` link order is not chain order.
- **Test quality:** Three new tests include a useful mixed-decoy pair test,
  but none exercises a cached hardlink-only farm, cache-before-size behavior,
  or interleaved path order. The farm test uses different content for its
  second inode and does not assert a real dedup outcome.
- **Risks/checks:** Medium correctness risk, not merely extra work. `cargo
  test` passed (25 tests), but rustfmt fails and Clippy `-D warnings` fails at
  `src/hld.rs:68`.
- **Verdict:** **needs-work** (do not merge as-is): move the distinct-inode
  size gate before cache lookup and restore chain-order merging; add targeted
  regressions and fix CI.

### `perf/top1-size-inode/nemochonk-maya-m` (`140e2d4`, `/home/john/hld-perf/top1-nemochonk`)

- **Correctness vs spec:** Conforms and has the cleanest core of the six.
  `inode_groups` is a Vec of `(size, paths)` with an inode-index map;
  `size_counts` gates each group before cache lookup or hashing. `paths[0]` is
  the representative, any cached path in the group may supply the digest, and
  the final merge iterates `path_inos`, preserving chain order and `dup[0]`.
  `update_cache` is untouched; empty-file exclusion and candidate error
  propagation remain intact.
- **Test quality:** Weakest of the six. Two new tests cover a two-file
  unique-size corpus and a dry-run hardlink farm. The farm test only counts
  digest log lines; it does not identify the representative, verify a real
  link, or assert the dedup outcome. It lacks a duplicate-pair test through
  the filter with a decoy, farm-alone, same-size/different-content, ordering,
  and cache-interaction coverage.
- **Risks/checks:** Low code risk, but the tests would not catch several
  candidate-selection regressions. `cargo test` passed (24 tests); rustfmt and
  Clippy both passed.
- **Verdict:** **needs-work** for tests only; the implementation itself is a
  strong ordered base.

### `perf/top1-size-inode/glimmer` (`1329b61`, `/home/john/hld-perf/top1-glimmer`)

- **Correctness vs spec:** The candidate algorithm is correct: groups retain
  first occurrence, `size_counts` counts distinct inodes, candidates are
  filtered before cache lookup/hash, `paths[0]` is the representative, and
  `update_cache` is untouched. However, expansion builds a new `digests` Vec
  group-by-group from `candidate_groups`, then feeds the unchanged merge loop.
  This is not `path_inos` chain order: interleaved `[A1, B1, A2]` becomes
  `[A1, A2, B1]`. `dup[0]` is still the first occurrence, but the explicit
  order-preservation requirement and `dup[1..]` link sequence are changed.
- **Test quality:** Strongest suite: five new tests cover unique sizes, a
  mixed-decoy pair, same-size/different-content files, a hardlink farm with
  exact digest counts and final inode assertions, and a farm-alone case. It
  does not cover interleaved ordering or a cached hardlink-only farm. Its
  `3 files` accounting assertion also belongs to the pre-Top-2 behavior and
  will need revisiting when Top 2 lands.
- **Risks/checks:** `cargo test` passed (27 tests); rustfmt and Clippy both
  passed. The ordering deviation is the only core implementation issue found.
- **Verdict:** **needs-work** for the order fix; otherwise the best test and
  CI base.

## Cross-branch comparison

**What the best implementation does that others miss:** Glimmer has the
broadest and most precise test suite, especially the farm-alone guarantee and
the same-size/different-content false-positive guard. NemoChonk has the
cleanest ordered core; Qwen4 and Inkling also preserve chain order, while
Qwen3.8 has strong exact-count farm assertions. No branch combines Glimmer’s
test breadth with the consensus `path_inos` merge without follow-up.

**What all six get right:** they group by `(dev,ino)`, count distinct inodes
per size (rather than paths), use a first-occurrence representative, expand a
candidate digest to its inode group, leave `update_cache` unchanged, retain
empty-file exclusion, and remove the old inode Mutex. Existing cache tests
pass on every branch, and no branch adds prefix hashing.

**Common defects and gaps:**

1. DeepSeek alone consults the cache before enforcing candidacy, creating a
   real cached-hardlink-farm false-positive path. Glimmer and DeepSeek also
   use group-major expansion, unlike the other four branches.
2. Four branches fail the repository’s rustfmt CI gate; DeepSeek also fails
   Clippy with warnings denied.
3. No branch adds a focused cache interaction test for an inode group, an
   explicit cache-warming exemption test, or an interleaved-order regression
   test. Most edge coverage is presence-based rather than exact-count/outcome
   based.
4. All six intentionally stop opening unique-size files in
   `find_file_duplicates`; consequently an unreadable unique-size file can no
   longer produce the old digest error there. The repaired `unreadable_file`
   tests correctly keep the unreadable file as a candidate, but the new
   user-visible skip/error semantics are not documented. No branch includes
   a performance benchmark for the claimed size-filter payoff.

## Consensus pick

**`perf/top1-size-inode/glimmer` (`1329b61`) is the best branch to build on,
conditional on one small merge correction.** It is the only branch that is
both rustfmt- and Clippy-clean, and it has the strongest coverage of the
failure modes most likely to regress silently. Replace its group-major
expansion with the `path_inos`-order merge used by Qwen4/Qwen3.8/Inkling/
NemoChonk, then retain its tests. NemoChonk (`140e2d4`) is the runner-up if
preferring the cleanest core with no ordering change, but its test suite must
be substantially expanded before it is merge-ready.

## Required adjustments

1. **Restore chain-order merging in Glimmer (and DeepSeek if reused).** Build
   an inode-to-digest lookup and iterate `path_inos` for the final merge, as
   NemoChonk/Qwen4 do. Add an interleaved-inode regression test asserting the
   exact path order and `dup[0]`.
2. **Fix DeepSeek’s cache gate before considering it.** Check
   `size_counts[size] >= 2` before consulting the returned cache map, so
   non-candidate groups cannot produce duplicate groups. Add a cached
   hardlink-farm-alone test and assert `0 B saved ... 0 files`; do not carry
   the cache-before-size pattern into the consensus branch.
3. **Raise the test floor on the landed branch.** Keep Glimmer’s farm-alone,
   same-size/different-content, mixed-decoy, exact-count, and real-link
   assertions. Add cache-group reuse, unique-size `-c` cache warming, and
   cache-plus-farm cases. If NemoChonk is chosen instead, its dry-run-only
   count test must become a real-run outcome test with path assertions.
4. **Unblock CI.** Run `cargo fmt --all` on Qwen4, Qwen3.8, Inkling, and
   DeepSeek; replace DeepSeek’s `or_insert_with(Vec::new)` with
   `or_default()`; rerun `cargo test`, rustfmt, and Clippy on the final
   branch.
5. **Document and measure the behavior change.** Record that unique-size
   files are not opened by `find_file_duplicates` (including the resulting
   unreadable-file error behavior), while `update_cache` still warms `-c`
   paths. Add a representative digest-count/timing benchmark before claiming
   the performance payoff; keep stale-cache validation as the separately
   documented contract issue rather than expanding Top 1 into Top 2/C7.
