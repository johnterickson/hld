# PR review — Top 1 (size + inode pre-filter), gufo/qwen4-35b, 2026-12-21

Scope: six local branches implementing FINAL-PLAN.md §4 "Top 1 — Hash only
size-colliding, distinct-inode candidates" on top of `master` @ `94a6ec6`.
Reviewed via `git diff master...<branch>`; `cargo test` run in every worktree
(all six: full suite green, no new compiler warnings — the 2 build warnings
are pre-existing `Cargo.toml` manifest warnings, identical on master).
Note: this reviewer's own branch (`qwen4-35b`) is included; findings there
should be weighted accordingly.

Spec conformance baseline (all six must satisfy): group by `(dev,ino)` with
first-occurrence order preserved; hash a representative only when ≥2 distinct
inodes share a size; expand digest to the whole inode group; cache lookup per
inode group (any path's cached digest may serve it); `update_cache` untouched
(cache-warming exemption); preserve empty-file exclusion, `dup[0]` = first
occurrence, error propagation; tests for unique-size corpus, duplicate pairs,
hardlink farm, existing cache tests.

## Per-branch findings

### perf/top1-size-inode/qwen4-35b (ca922d1) — `cargo test`: 15+9 passed

- **Correctness vs spec:** Conforms. Grouping via `group_of_ino`/`group_paths`
  (first occurrence = `group[0]`), `size_ino_count` counts distinct inode
  groups per size, candidates filtered at ≥2, cache-first via
  `group.iter().find_map(cache.get)`, merge iterates `path_inos` in order so
  master's exact output ordering is preserved. `update_cache` untouched.
  Empty-file exclusion and error propagation preserved (collect into
  `Result<HashMap<..>>` still fails the run).
- **Test quality:** 3 new tests + necessary `unreadable_file` repair (second
  same-size file so the unreadable one is still a candidate). Good: mixed
  decoy (`duplicate_pair_found_among_unique_sizes` asserts the unique-size
  file is never hashed while both colliding files are, and the pair ends up
  linked). Farm test asserts first occurrence hashed, siblings not. Missing:
  farm-alone (no size collision → no hashing) and same-size-different-content
  (no false positive) cases; no exact digest-count assertions.
- **Risks:** Low. `HashMap<usize, Hash>` for digests is fine; one extra
  `Vec<Vec<&PathBuf>>` of path refs, negligible.
- **Verdict:** accept.

### perf/top1-size-inode/qwen3.8-flash-next (0a55675) — `cargo test`: 14+9 passed

- **Correctness vs spec:** Conforms. `ino_groups` (inode → (size, paths)),
  `size_groups` (size → inodes) filtered at `len() >= 2` = ≥2 distinct
  inodes; per-inode digest cache-first then `file_digest(group[0])`; merge
  iterates `path_inos` in order (exact master ordering preserved).
  Candidate iteration order is HashMap-nondeterministic, but groups are
  hashed independently, so results are deterministic. `update_cache`
  untouched.
- **Test quality:** 2 new tests, but the strictest of the council:
  `count(1)` assertions on each digest line, asserts `hardlinking` message,
  and final inode equality. Farm test covers farm + same-content distinct
  inode. Missing: mixed unique-size decoy alongside a duplicate pair, and
  farm-alone; no same-size-different-content case.
- **Risks:** Low. Slightly more allocation (two HashMaps of inodes/paths)
  than the Vec-index variants; immaterial.
- **Verdict:** accept.

### perf/top1-size-inode/inkling-2-mini (f93b526) — `cargo test`: 15+9 passed

- **Correctness vs spec:** Conforms. Structurally near-identical to
  qwen4-35b (parallel Vecs `group_ino`/`group_paths`/`group_size` +
  `group_idx` map, `colliding` candidate list, `digest_by_inode`,
  path_inos-order merge). Cache-first per group, `group[0]` representative,
  `update_cache` untouched.
- **Test quality:** 3 new tests + `unreadable_file` repair. Farm test also
  asserts the (current, unfixed) accounting line "2 files" and final inode
  equality — good. Missing: farm-alone, same-size-different-content, mixed
  decoy (its pair test has no unique-size decoy).
- **Risks:** Low. The `entry().or_insert_with()` closure that pushes into
  sibling Vecs is clever but compiles and is correct; marginally harder to
  read than the plain match.
- **Verdict:** accept.

### perf/top1-size-inode/deepseek-1214 (02487a8) — `cargo test`: 15+9 passed

- **Correctness vs spec:** Conforms on all required points: `(dev,ino)`
  grouping with `inode_order` first-occurrence, `size_counts` over distinct
  inodes, cache-first per group, `update_cache` untouched, empty-file
  exclusion and error propagation preserved. Two deviations, both benign:
  (1) cache is consulted for *every* inode group before the size check, so
  unique-size groups whose paths are cached still yield a digest — harmless
  (identical content implies identical size, so no false duplicates; the
  singleton vec is filtered by `len() >= 2`), but it is extra work and a
  subtle departure from "hash only size-colliding" framing; (2) the merge
  expands digests **per inode group** (`inode_order.zip(group_digests)`),
  so paths within a duplicate group are ordered by group, not by global
  `path_inos` order (e.g. `[A,C,B]` instead of master's `[A,B,C]`). `dup[0]`
  is still the global first occurrence (proof: the group containing the
  globally-first path has its inode first in `inode_order`), which is all
  the spec requires, but it is an observable output-order change vs master
  (link order within `dup[1..]`, debug-log order).
- **Test quality:** 3 new tests + `unreadable_file` repair (uses explicit
  `hld!(foo, bar)` instead of a glob — deterministic, fine). Mixed decoy
  test present and strict. Farm test omits final-state assertion (its `other`
  has same size but different content, so nothing to assert — acceptable).
  Missing: farm-alone, same-size-different-content.
- **Risks:** Low-medium (the order deviation above is the only behavioral
  delta beyond spec; no correctness impact found).
- **Verdict:** accept with the order note; prefer path_inos-order merge.

### perf/top1-size-inode/nemochonk-maya-m (140e2d4) — `cargo test`: 14+9 passed

- **Correctness vs spec:** Conforms, and the cleanest implementation of the
  six: `inode_groups: Vec<(size, Vec<path>)>` + `inode_indices` map,
  `Option<Hash>` per group (no separate candidates vec), merge iterates
  `path_inos` in order → exact master ordering preserved. Cache-first per
  group, `paths[0]` representative, `update_cache` untouched.
- **Test quality:** **Weakest of the six.** 2 new tests + `unreadable_file`
  repair. `unique_sizes_are_not_hashed` (2 files) and a dry-run-only farm
  test that merely counts `computing digest` lines == 2. Missing: explicit
  "duplicate pair still found *through the filter*" test (relies on the
  pre-existing suite), mixed unique-size decoy, farm-alone,
  same-size-different-content; the farm test never verifies an actual link.
- **Risks:** Low implementation risk; the test gap is the risk — a future
  regression in candidate selection or cache interaction would not be caught
  by this branch's own tests.
- **Verdict:** needs-work (tests only; implementation is the best of the six).

### perf/top1-size-inode/glimmer (1329b61) — `cargo test`: 17+9 passed

- **Correctness vs spec:** Conforms. `groups: Vec<((dev,ino), size, paths)>`
  + `group_index`, `size_counts` over distinct inodes, candidate groups
  filtered at ≥2, cache-first per group, `paths[0]` representative,
  `update_cache` untouched, empty-file exclusion and error propagation
  preserved. Same deviation as deepseek: merge builds a `digests` vec by
  expanding **per candidate group**, so within-group path order follows group
  order rather than global `path_inos` order (`dup[0]` still safe, same
  proof as above; top-level group order was already HashMap-nondeterministic
  on master).
- **Test quality:** **Best of the six** (5 new tests, +175 test lines):
  unique-size corpus; mixed decoy (`only_size_colliding_files_are_hashed`);
  `same_size_different_content_is_not_deduplicated` (guards against false
  positives — nobody else has it); `hardlink_farm_is_hashed_once_per_inode`
  with exact digest counts and final inode assertion; and the unique
  `hardlink_farm_alone_is_not_hashed` edge case (a farm with no size
  collision must skip hashing entirely — nobody else has it). `unreadable_file`
  repair makes `bar` (not `foo`) unreadable — harmless, still deterministic.
- **Risks:** Low; the within-group reordering is the only behavioral delta.
- **Verdict:** accept.

## Cross-branch comparison

**What the best implementation (glimmer) does that others miss:**
the two unique edge-case tests — same-size-different-content (no false
dedup) and farm-alone (no size collision → zero hashing) — plus exact
`count`-style digest assertions and final-inode state checks. qwen3.8's
`count(1)` assertions are the runner-up rigor.

**Common to all six (correctly done):** `(dev,ino)` grouping keyed on both
fields; size filter counting *distinct inodes* (not paths); first-occurrence
representative; cache-first lookup scoped to the inode group; `update_cache`
untouched (cache-warming exemption preserved); empty-file exclusion kept;
errors still abort the run; `Mutex` import removed; the existing
`deduplication_with_cache` test passes unmodified on all six, confirming the
cache-serves-group semantics.

**Common defect / shared gap:**
1. **All six silently change error behavior for unique-size unreadable
   files** and all six had to rewrite `unreadable_file` to add a same-size
   sibling so the error still surfaces. That rewrite is the *correct*
   consequence of the spec, but no branch documents the new semantic
   ("a file whose size is unique among candidates is never opened, so it
   cannot fail") in code comments, README, or changelog.
2. **No branch adds a cache-interaction test specific to the filter** (e.g.
   cached digest for one hardlink sibling serving the whole group); all
   rely on the pre-existing `deduplication_with_cache`.
3. Minor: none of the six leaves a benchmark or fixture hook for the plan's
   step-0 harness (out of Top 1 scope, but the payoff claim remains
   unmeasured on these branches).

**Distinguishing deviations:** deepseek consults the cache for non-candidate
groups too (harmless, slightly wasteful); qwen3.8 iterates HashMaps for
candidate selection (nondeterministic order, deterministic results);
deepseek + glimmer reorder within duplicate groups (see above); qwen4,
qwen3.8, inkling, nemochonk preserve master's exact output order.

## Consensus pick

**glimmer (1329b61)** is the best branch to build on, with one adjustment.
Rationale: it is fully spec-conformant, has by far the strongest test suite
(the only branch covering the false-positive and farm-alone edge cases, with
exact counts and final-state assertions), and its single deviation
(within-group path order) is within the spec's preservation list and is a
~5-line fix. The council's *majority implementation pattern* (4/6: inode
group index + distinct-inode size count + merge iterating `path_inos` in
order) should be adopted into it — nemochonk's `Vec<(size, paths)>` +
`Option<Hash>` shape is the cleanest instance of that pattern and its merge
loop is the exact code glimmer needs. nemochonk alone has the best core but
the weakest tests; deepseek's cache-before-size-check and per-group
expansion should not be carried forward.

## Required adjustments (prioritised)

1. **glimmer (and deepseek if reused): restore exact master output order.**
   Replace the per-group `digests` expansion with a merge that iterates
   `path_inos` and looks up each path's group digest (nemochonk/qwen4
   pattern). Keeps `dup[0]` semantics identical and removes the only
   observable behavioral delta vs master.
2. **Document the new skip semantic everywhere it lands.** Add a code
   comment in `find_file_duplicates` and a README/CHANGELOG line: files
   whose size is held by a single distinct inode are never opened or hashed,
   so e.g. an unreadable unique-size file no longer errors. This is the
   intended Top 1 behavior but is user-visible.
3. **Port glimmer's two unique tests into the landed branch** (or keep
   glimmer's suite wholesale): `same_size_different_content_is_not_deduplicated`
   and `hardlink_farm_alone_is_not_hashed`. If nemochonk's core is chosen
   instead, these plus a "duplicate pair found through the filter" test and
   a mixed-decoy test are mandatory before merge.
4. **Add one cache-interaction test for the filter:** warm the cache with
   one hardlink sibling, run with `-c` pointing at it, assert the group is
   served from cache (no `computing digest`) and still deduplicated — this
   pins the "any path's cached digest may serve the group" rule that only
   the pre-existing suite covers indirectly.
5. **deepseek-specific (if its cache-first ordering is kept):** move the
   size check before the cache lookup so non-candidate groups do no work at
   all; otherwise drop the point by adopting adjustment 1.