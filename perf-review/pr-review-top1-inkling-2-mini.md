# PR review — Top 1 (size + inode pre-filter), gufo/inkling-2-mini, 2026-12-21

Scope: six local branches implementing FINAL-PLAN.md §4 "Top 1 — Hash only
size-colliding, distinct-inode candidates" on top of `master` @ `94a6ec6`
(worktrees under `/home/john/hld-perf/top1-*/`). All six were inspected via
`git diff master...<branch>` and each worktree ran `cargo test` — **all six
green** (qwen4 15+1+9, qwen3.8 14+1+9, inkling 15+1+9, deepseek 15+1+9,
nemochonk 14+1+9, glimmer 17+1+9). `update_cache` is byte-identical to master
in all six, so the cache-warming exemption is preserved everywhere. The only
build warning (`Cargo.toml` `homepage` redundant with `documentation`) is a
pre-existing pre-existing manifest warning, identical on master.

Where this review differs from the qwen4-35b review's conclusion, it says so
explicitly — that review called the deepseek cache-ordering deviation
"benign"; my empirical check shows it is not.

Spec conformance baseline (all six must satisfy): group by `(dev,ino)` with
first-occurrence order preserved; hash a representative only when ≥2 distinct
inodes share a size; expand the digest to every path in the inode group; cache
lookup per inode group (any path's cached digest may serve it); `update_cache`
untouched (cache-warming exemption); preserve empty-file exclusion, `dup[0]` =
first occurrence, error propagation; tests for unique-size corpus, duplicate
pairs, hardlink farm, existing cache tests.

## Per-branch findings

### perf/top1-size-inode/qwen4-35b (ca922d1) — cargo test: 15+1+9 passed

- **Correctness vs spec:** Conforms. `group_of_ino`/`group_sizes`/`group_paths`
  first-occurrence grouping; `size_ino_count` counts *distinct inode groups*
  per size (not paths); candidates filtered at `>= 2` before any hashing, so a
  unique-size group is never opened; cache lookup is per group via
  `group.iter().find_map(|path| cache.get(*path))`; `group[0]` is the
  representative; merge iterates `path_inos` in chain order, so master's exact
  output ordering is preserved; `update_cache` untouched.
- **Test quality:** 3 new tests (unique-size corpus, mixed-decoy duplicate
  pair, farm with a same-size twin) + necessary `unreadable_file` repair
  (second same-size file so the unreadable one stays a candidate). Decent,
  but no exact digest-count assertions and no farm-alone / same-size-different-
  content cases.
- **Risks:** Low. Representative `group[0]` is correct; `HashMap<usize, Hash>`
  for digests is fine.
- **Verdict:** accept.

### perf/top1-size-inode/qwen3.8-flash-next (0a55675) — cargo test: 14+1+9 passed

- **Correctness vs spec:** Conforms. `ino_groups` (inode → (size, paths)) +
  `size_groups` (size → inodes) filtered at `inos.len() >= 2` = ≥2 distinct
  inodes; candidate iteration is HashMap-order (nondeterministic) but groups
  hash independently so results are deterministic; cache-first per group;
  merge iterates `path_inos` in order (exact master ordering).
- **Test quality:** 2 new tests, with the strictest assertions in the council
  (`.count(1)` per digest line, `hardlinking` message check, final inode
  assertion). Missing: mixed unique-size decoy, farm-alone, same-size-
  different-content.
- **Risks:** Low. Slightly more allocation (two HashMaps) — immaterial.
- **Verdict:** accept.

### perf/top1-size-inode/inkling-2-mini (f93b526) — cargo test: 15+1+9 passed

- **Correctness vs spec:** Conforms. Parallel Vecs (`group_ino`/`group_paths`/
  `group_size`) + `group_idx` map; `colliding` candidates filtered at
  `size_count >= 2`; cache-first per group; representative `group[0]`; merge
  iterates `path_inos` in order (master's exact output order). `update_cache`
  untouched.
- **Test quality:** 3 new tests + `unreadable_file` repair. Farm test is the
  strongest of the non-glimmer branches (asserts farm hashed once, siblings
  never, final `inos` equality). No exact digest-count assertion; no
  farm-alone / same-size-different-content cases.
- **Risks:** Low. The `entry().or_insert_with()` closure that pushes into
  three sibling vectors is clever but correct; marginally denser to read.
- **Verdict:** accept.

### perf/top1-size-inode/deepseek-1214 (02487a8) — cargo test: 15+1+9 passed

- **Correctness vs spec:** **One real violation — the size-collision gate is
  not enforced.** The cache lookup runs *before* the distinct-inode size check:
  `if let Some(digest) = paths.iter().find_map(|path| cache.get(*path).copied()) { return Ok(Some(digest)); }`
  returns a digest for a unique-size inode group whenever any of its paths is
  in the returned cache map. A unique-size hardlink farm containing a `-c`
  path is therefore reported as duplicates. Empirically confirmed on the
  branch's own debug binary (lone farm + `-c` path, 35-byte files):
  output is `70 B saved in the deduplication of 2 files` vs `0 B saved in the
  deduplication of 0 files` on all five other branches. That is a spec
  breach ("hash a representative only if ≥2 distinct inodes share its size"),
  not a harmless extras-work note, and it inflates dedup accounting — the
  duplicate "is" the same inode, so nothing is linked (`hardlink_deduplicate`
  and `file_hardlinks` would skip it), yet the run reports files deduplicated
  and bytes saved. `dup[0]` is still the global first occurrence (the group
  containing the first path is first in `inode_order`, so the first-pushed
  path of that group is the global first), but the merge expands digests
  per inode group, so within-duplicate-group path order differs from master
  (e.g. `[A,C,B]` instead of master's `[A,B,C]`). `update_cache` untouched.
- **Test quality:** 3 new tests + `unreadable_file` repair (explicit
  `hld!(foo, bar)` — fine). Mixed-decoy test is good; no farm-alone /
  same-size-different-content cases; no test covers the cache-ordering bug
  above (nothing in the suite would catch it).
- **Risks:** Medium — this is the only branch that produces a false duplicate
  report from the new fast path.
- **Verdict:** needs-work. Fix: move the distinct-inode size-collision check
  ahead of the cache lookup (non-candidate groups must not be opened or
  digested at all), and make the merge iterate `path_inos` in order (or
  prove the group-major order is acceptable). Do not merge as-is.

### perf/top1-size-inode/nemochonk-maya-m (140e2d4) — cargo test: 14+1+9 passed

- **Correctness vs spec:** Conforms and is the cleanest core of the six:
  `inode_groups: Vec<(size, Vec<path>)>` + `inode_indices` map; `Option<Hash>`
  per group (no separate candidates vec); size check first, then cache
  lookup; merge iterates `path_inos` in chain order (exact master ordering);
  `update_cache` untouched.
- **Test quality:** **Weakest of the six.** 2 new tests + `unreadable_file`
  repair. `unique_sizes_are_not_hashed` (2 files), and a dry-run-only farm
  test that merely counts `computing digest` lines == 2 in stderr. No
  mixed-decoy test, no farm-alone case, no same-size-different-content case,
  no real-run dedup assertion in the farm test.
- **Risks:** Low implementation risk; test gap is the risk — the two tests
  would not catch a regression in candidate selection or cache interaction.
- **Verdict:** needs-work (tests only; the implementation itself is the best
  core of the six and is a fine base if the test suite is brought up to the
  council bar).

### perf/top1-size-inode/glimmer (1329b61) — cargo test: 17+1+9 passed

- **Correctness vs spec:** Conforms. `groups: Vec<((dev,ino), size, paths)>`
  + `group_index`; `size_counts` over distinct inodes; candidates filtered at
  `>= 2` before any hashing (cache lookup only on candidates); `paths[0]`
  representative; cache-first per group; `update_cache` untouched;
  empty-file exclusion and error propagation preserved. Two minor notes:
  (1) the merge builds a `digests` vec by expanding **per candidate group**
  rather than by iterating `path_inos`, so within-duplicate-group path order
  follows group order instead of master's chain order (`dup[0]` is still the
  global first occurrence — the first group's first path is the first path
  overall — so semantics are preserved); (2) group iteration for candidate
  selection is in Vec order, not HashMap order, which is arguably better than
  qwen3.8's HashMap-order iteration.
- **Test quality:** **Best of the six.** 5 new tests: unique-size corpus;
  mixed decoy (`only_size_colliding_files_are_hashed`, both directions);
  `same_size_different_content_is_not_deduplicated` (false-positive guard);
  `hardlink_farm_is_hashed_once_per_inode` (exact digest-count assertions +
  final inode equality + `3 files` count); and the unique
  `hardlink_farm_alone_is_not_hashed` edge case (lone farm → no hashing,
  `0 B saved`). `unreadable_file` repair makes `bar` (not `foo`) unreadable —
  harmless, still deterministic.
- **Risks:** Low; the within-group reordering is the only behavioral delta
  from master and does not change `dup[0]` or any false-positive behaviour.
- **Verdict:** accept.

## Cross-branch comparison

**What the best implementation (glimmer) does that others miss:**
the two unique edge-case tests — same-size-different-content (no false dedup
between size-colliding distinct inodes) and farm-alone (no size collision →
zero hashing, the spec's central guarantee) — plus exact `count`-style digest
assertions and final-inode state checks. It also keeps candidate selection
in Vec order. qwen3.8's `.count(1)` assertions are the runner-up rigor.

**Common to all six (correctly done):** `(dev,ino)` grouping keyed on both
fields; size filter counting *distinct inodes* (not paths); first-occurrence
representative (`group[0]`); cache-first lookup scoped per inode group;
`update_cache` untouched (cache-warming exemption preserved); empty-file
exclusion kept; errors still abort the run (`unreadable_file` repaired in all
six, glob-based for most); `Mutex` import removed; the pre-existing
`deduplication_with_cache` test passes unmodified on all six, confirming
cache-serves-group semantics.

**Common defects / shared gaps:**
1. **All six silently change error semantics for unique-size unreadable
   files** and all six had to rewrite `unreadable_file` to give the
   unreadable file a same-size sibling so the error still surfaces. That is
   the intended spec behavior, but no branch documents it — not in code
   comments, README, or commit message.
2. **No branch adds a cache-interaction test specific to the filter** (e.g.
   one hardlink sibling cached, group served from cache, still deduplicated);
   all rely on the pre-existing `deduplication_with_cache`.
3. No branch includes any benchmark/fixture hook for the plan's step-0
   harness — the payoff claim remains unmeasured on these branches (out of
   Top 1 scope, but worth recording).

**Distinguishing deviations:** deepseek consults the cache for non-candidate
groups (empirically false positive — see its section); deepseek + glimmer
reorder within duplicate groups (dup[0] preserved in both); qwen3.8
iterates HashMaps for candidate selection (nondeterministic order,
deterministic results); qwen4, qwen3.8, inkling, nemochonk preserve master's
exact output order.

## Consensus pick

**glimmer (1329b61)** is the best branch to build on, with one tidy-up.
Rationale: it is the only branch whose tests cover the false-positive and
farm-alone edge cases (the two failure modes most likely to be introduced
silently), it keeps everything else spec-conformant, and its only
deviation — group-major ordering within a duplicate group — is cosmetic with
`dup[0]` preserved, and is cheap to fix (~5 lines: iterate `path_inos` and
lookup each path's group digest, the nemochonk/qwen4 pattern). qwen3.8 is the
strongest runner-up on test rigor; nemochonk has the cleanest core but the
weakest tests and should not merge as-is. deepseek's cache-before-size-check
is the one finding that must not be carried forward (see its section); even
though that reviewer called it harmless, it demonstrably is not.

## Required adjustments (prioritised)

1. **deepseek: fix the cache-ordering bug before merge** (or drop the
   branch). Move the distinct-inode size-collision check ahead of the cache
   lookup so non-candidate groups are never opened or digested; make the
   merge iterate `path_inos` in chain order (preferred) or prove group-major
   order acceptable. Add the `hardlink_farm_alone_is_not_hashed`-style test
   for the `-c`-path-in-farm case that currently produces a false positive.
2. **glimmer (and any reused core): restore exact master output order** in
   the final merge (iterate `path_inos`, look up each path's group digest).
   Keeps `dup[0]` semantics and any log-order/tests identical to master.
3. **Document the new skip semantic** in `find_file_duplicates` (code comment)
   and README: files whose size is held by a single distinct inode are never
   opened or hashed, so an unreadable unique-size file no longer errors.
   This is the intended behavior but is user-visible.
4. **Port glimmer's two unique tests** (same-size-different-content,
   farm-alone) into the landed branch — or keep glimmer's suite wholesale.
   qwen3.8's `.count(1)` assertions are worth keeping in the same pass.
5. **Add one cache-interaction test specific to the filter**: warm a cache
   with one hardlink sibling, run with `-c` pointing at it, assert the group
   is served from cache (no `computing digest`) and still deduplicated —
   pins the "any path's cached digest may serve the group" rule that only
   indirect coverage exists for today.
