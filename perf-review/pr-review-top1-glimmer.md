# Top 1 (size+inode pre-filter) combined review — Glimmer (`unsloth/glimmer`), 2026-12-21

Spec: `perf-review/FINAL-PLAN.md` §4 Top 1 — in `find_file_duplicates` only:
group by `(dev,ino)` (first occurrence, `chain(caches, paths)` order),
count distinct inodes per size, hash one representative only when ≥2
distinct inodes share a size, expand the digest to the whole inode group,
any path's returned-cache digest may serve the group, `update_cache`
unchanged (cache-warming exemption), preserve empty-file exclusion,
`dup[0]` = first occurrence, and error propagation. Base `master@94a6ec6`.
All six diffs inspected with `git diff master...<branch>`; `cargo test`
run in all six worktrees — **all pass** (qwen4: 15, qwen3.8: 14,
inkling: 15, deepseek: 15, nemochonk: 14, glimmer: 17 integration tests,
plus unit/doc suites). No branch was modified. All six touch only
`src/hld.rs` (`find_file_duplicates`) and `tests/tests.rs`; none touches
`update_cache`, adds prefix hashing, or changes other behaviour.

## Per-branch findings

### `perf/top1-size-inode/qwen4-35b` (`ca922d1`) — verdict: **accept**

- **Correctness vs spec:** Good. Index-based inode groups in first-occurrence
  order; distinct-inode size counts; candidates hashed in parallel, cache
  checked against *any* path in the group (`find_map`), representative
  `group[0]`; final merge re-walks `path_inos` in original order, so
  `dup[0]` is explicitly preserved. Empty exclusion and error propagation
  (`collect::<Result<HashMap<_,_>>>()?`) preserved; `Mutex` race removed.
- **Test quality:** Three new tests, all well targeted: unique sizes
  (3 distinct sizes, no `computing digest`), duplicate pair among unique
  sizes (asserts per-file hashing and non-hashing of the decoy), hardlink
  farm with a distinct same-size inode (asserts first path hashed,
  hard links not). `unreadable_file` correctly adapted to a same-size pair.
  Gaps: farm test asserts no linking outcome / no exact digest count;
  no same-size-different-content or cache test.
- **Risks:** Low. `par_iter().collect::<Result<HashMap<usize, Hash>>>()`
  is unusual but sound (candidate indices are unique). No cache-order
  (`dup[0]` from a `-c` path) test.

### `perf/top1-size-inode/qwen3.8-flash-next` (`0a55675`) — verdict: **accept**

- **Correctness vs spec:** Correct. `HashMap` inode groups (first size
  wins), size groups over *distinct* inodes, `into_par_iter` over colliding
  sizes only, any-path cache lookup, then a final merge in `path_inos`
  order restoring `dup[0]`. `update_cache` untouched.
- **Test quality:** Two new tests, both strong: unique sizes (3 files,
  asserts `0 B saved … 0 files` and no digest) and hardlink farm
  (`.count(1)` per expected digest, hard links absent, `hardlinking`
  assertion, final inode equality). `unreadable_file` adapted to a
  same-length pair. Gaps: no duplicate-pair-among-uniques test and no
  cache/`-c` test (relies on pre-existing `deduplication_with_cache`);
  no farm-alone test.
- **Risks:** Low. `size_groups` is built from `HashMap` iteration, so
  hash order is nondeterministic — harmless because the merge re-orders,
  but it makes the code harder to reason about than the ordered-vector
  variants.

### `perf/top1-size-inode/inkling-2-mini` (`f93b526`) — verdict: **accept**

- **Correctness vs spec:** Correct. Ordered `group_paths`/`group_size`
  vectors indexed by a `HashMap`; distinct-inode size counts; colliding
  groups only; any-path cache lookup; merge in `path_inos` order.
- **Test quality:** Three new tests: unique corpus (2 files, `0 files`
  saved, no digest), duplicate pair (asserts saved-bytes count), hardlink
  farm (first + distinct inode hashed, hard link not, `2 files` saved).
  `unreadable_file` adapted to a same-size pair. Gaps: duplicate-pair
  test only asserts generic `computing digest`, not per-file; no
  same-size-different-content, cache, or farm-alone test.
- **Risks:** Low, one style smell: the grouping uses
  `HashMap::entry(...).or_insert_with(|| { …push…; len - 1 })` — a
  side-effecting closure inside `or_insert_with`. It is correct (the
  closure runs only when vacant) but fragile to refactor and easy to
  misread.

### `perf/top1-size-inode/deepseek-1214` (`02487a8`) — verdict: **needs-work**

- **Correctness vs spec:** Mostly correct, one real spec deviation. The
  cache lookup runs **before** the size gate: a cached unique-size inode
  still gets a digest and is expanded into `res`. Consequences: (a) a
  *cached* hardlink farm alone (≥2 paths, one inode) is reported as a
  duplicate group, while an *uncached* farm alone is dropped — the
  distinct-inode rule is applied inconsistently, and the other five
  branches all drop farm-alone groups; (b) it contradicts the spec's
  "hash a representative only if ≥2 distinct inodes share its size"
  ordering (a cache hit is not hashing, so the cost is nil, but the
  observable behaviour differs). Non-cached paths, duplicate pairs,
  empty exclusion, and error propagation are fine; merge iterates
  `inode_order` (first-occurrence group order), preserving `dup[0]`.
  `update_cache` untouched.
- **Test quality:** Three new tests, adequate: unique sizes, duplicate
  pair with unique decoy (per-file assertions), hardlink farm with a
  same-size *different-content* distinct inode (per-file assertions).
  `unreadable_file` adapted via explicit file arguments. No test covers
  the cached-unique-size / farm-alone divergence above, nor any `-c`
  cache-serving case.
- **Risks:** Medium-low. The cache-before-size order also invites future
  regressions (e.g. someone "optimising" by trusting cached digests for
  unique sizes in other paths). Several `unwrap()`s on internally-built
  maps — safe today, but panic-prone if the construction changes.

### `perf/top1-size-inode/nemochonk-maya-m` (`140e2d4`) — verdict: **needs-work**

- **Correctness vs spec:** Correct. Ordered `Vec` inode groups, size gate
  before cache lookup, any-path cache lookup, `Vec<Option<Hash>>` indexed
  by group, merge in `path_inos` order. This is arguably the cleanest
  production shape of the six. `update_cache` untouched.
- **Test quality:** Weakest of the six — only two new tests. Unique
  sizes (2 files, no digest assertion beyond absence of `computing
  digest`; no `0 files` assertion) and a `--dry-run` hardlink farm
  asserting an exact digest count of 2 (good for once-per-inode, but
  dry-run proves no linking and there is no distinct-inode linking
  assertion). No duplicate-pair-among-uniques, same-size-different-
  content, cache, or farm-alone test. `unreadable_file` adapted well
  (same-content pair).
- **Risks:** Low in production code; the risk is untested surface area.
  The two new tests would not catch a regression that hashed unique
  sizes *and* linked correctly, or that broke cache-served groups.

### `perf/top1-size-inode/glimmer` (`1329b61`) — verdict: **accept**

- **Correctness vs spec:** Correct. Ordered groups by first occurrence,
  distinct-inode size counts, candidate groups filtered before hashing,
  any-path cache lookup, representative `paths[0]`, expansion in group
  order (group order = first-occurrence order, so `dup[0]` is preserved).
  `update_cache` untouched; empty exclusion and error propagation
  preserved. `unreadable_file` adapted by making the second, same-size
  file the unreadable one.
- **Test quality:** Best of the six — five new tests covering every
  spec bullet that is observable via the CLI: unique sizes, only
  size-colliding files hashed (per-file positive and negative
  assertions), same-size different content not deduplicated, hardlink
  farm hashed exactly once per inode (exact count 2, first + distinct
  inode, hard links absent), and hardlink farm alone not hashed
  (the distinct-inode rule made explicit).
- **Risks:** Low. `candidate_groups` drops inode identity after
  filtering, relying on zip-alignment with `group_digests` — correct but
  implicit; a comment (already present in spirit) should stay. No
  `-c`/cache-serving test, like all six.

## Cross-branch comparison

What the best implementation does that others miss: **Glimmer** is the
only branch with a *farm-alone* test (single distinct inode, multiple
paths → no hashing, no group) and the only one with a dedicated
same-size-different-content test. Qwen4 and Qwen3.8 come closest on
production clarity/test strength respectively; NemoChonk's production
shape (`Vec<Option<Hash>>`, gate-then-cache) is the cleanest to read.

Common defects (all six):

1. **No cache-specific Top 1 tests.** None adds a test for the
   any-path cache lookup (only a non-representative path cached), for a
   unique-size `-c` path still being warmed by `update_cache`, or for a
   `-c` path serving as `dup[0]` (the `tests/tests.rs:165-234` scenario
   exercised only through the pre-existing cache tests, which all pass).
   The exemption is preserved structurally (`update_cache` untouched in
   all six), but it is untested against this change.
2. **No `dup[0]`-determinism test** with interleaved / cache-first
   ordering; all rely on merge-order reasoning. (DeepSeek's group-order
   merge and Glimmer's candidate-order expansion both preserve it by
   construction, but nothing pins it.)
3. **Farm-alone semantics are implicit.** Five branches drop a
   single-inode multi-path group; DeepSeek reports it when cached.
   The spec's distinct-inode rule implies the drop, but no branch
   (except Glimmer's test) documents/decides it — worth one sentence
   before Top 2 accounting builds on `dup.len() - 1`.
4. **No performance measurement** in any branch (all test via
   `computing digest` log lines). Acceptable for this phase, but the
   win is asserted, not measured.

## Consensus pick

**`perf/top1-size-inode/glimmer` (`1329b61`)** — closest to consensus /
best to build on. It is the only implementation whose tests pin *all*
four spec behaviours (unique-size skip, collision-only hashing,
once-per-inode, distinct-inode farm-alone rule) with exact, per-file
assertions, its production code is correct and order-preserving, and
the full suite passes. Qwen4 (`ca922d1`) is a close second and its
explicit `path_inos` merge is the clearest `dup[0]` argument; DeepSeek
and NemoChonk need the fixes below before they are mergeable.

## Required adjustments (prioritised)

1. **(P0, for the chosen branch) Add cache tests before merging:**
   (a) unique-size `-c` path is still hashed by `update_cache` and the
   cache warms; (b) a group whose only cached path is a non-first hard
   link is served from cache without `computing digest`; (c) a `-c`
   path remains a possible `dup[0]` in a duplicate group.
2. **(P0 if DeepSeek is used) Move the size gate before the cache
   lookup** so cached unique-size inodes are dropped like uncached
   ones; replace the `unwrap()`s on internally-built maps with
   fallible/`expect`-free handling or keep them only with a comment.
3. **(P1) Pin `dup[0]` determinism:** add a test with a cache path
   preceding regular paths (and/or interleaved hard links) asserting
   the first-occurrence path is the one linked from.
4. **(P1) Record the farm-alone decision** in code/README: a group of
   paths sharing one inode is not a duplicate candidate (already
   linked), so Top 2 must not count it.
5. **(P2, test backfill if picking another branch)** Port Glimmer's
   `hardlink_farm_alone_is_not_hashed` and
   `same_size_different_content_is_not_deduplicated` tests; for
   NemoChonk also add a non-dry-run farm linking assertion and a
   duplicate-pair-among-uniques test.
6. **(P2, style)** Inkling: replace the side-effecting
   `or_insert_with` closure with an explicit `match` on `group_idx.get`.
   Qwen3.8: consider ordered vectors instead of `HashMap` iteration to
   keep hash order deterministic by construction.
7. **(P2) Measure once on the harness** (unique-size corpus digest
   count / wall time) before claiming the win; log-line tests prove
   behaviour, not speed.
