# Top 1 PR review — hash only size-colliding, distinct-inode candidates

Model: `project-maya/deepseek-1214-maya-xs`. Change: Top 1 size+inode pre-filter
(`src/hld.rs` `find_file_duplicates` only). Date: 2026-12-21. Base: `master`
@ `94a6ec6`. All six implementations are local branches; no branch/worktree or
existing `perf-review` file was modified.

Test execution: `cargo test` was run in all six worktrees and passed in every
one (no skips). Integration-suite counts: qwen4 15, qwen3.8 14, inkling 15,
deepseek 15, nemochonk 14, glimmer 17; each run also passed the 1-test and
9-test suites.

## Per-branch findings

### `perf/top1-size-inode/qwen4-35b` (`ca922d1`, `/home/john/hld-perf/top1-qwen4`)

- **Correctness vs spec:** compliant. Metadata loop collects `(path, (dev,ino), size)` and excludes empty files. Groups paths by `(dev,ino)` preserving first occurrence in `group_paths`; counts distinct inodes per size; hashes only groups whose size count is `>= 2`; representative is `group[0]`; cache lookup is `group.iter().find_map(|path| cache.get(*path))` (any cached path serves the group); merge iterates `path_inos` in `chain(caches, paths)` order (`src/hld.rs:100`), so `dup[0]` is the first occurrence. `update_cache` is untouched, error propagation is preserved.
- **Test quality:** 3 new tests plus the modified `unreadable_file`. `unique_sizes_are_not_hashed` checks no digest; `duplicate_pair_found_among_unique_sizes` includes a unique-size decoy and checks digest/linking; `hardlink_farm_hashed_once_per_inode` checks the representative `base` is hashed and `link1`/`link2` are not, but does not assert `other` is hashed, the saved count, or the linking/inode outcome. Missing: hardlink-farm-alone unique-size test, same-size-different-content test, cache-group reuse/cache-warming test, ordering regression test.
- **Risks:** weak hardlink-farm outcome assertion; no test for cache digest reuse across an inode group or cache path as `dup[0]`.
- **Verdict:** **accept** (implementation meets spec; strengthen the hardlink-farm test).

### `perf/top1-size-inode/qwen3.8-flash-next` (`0a55675`, `/home/john/hld-perf/top1-qwen3.8`)

- **Correctness vs spec:** compliant. `ino_groups` stores `(len, paths)` per inode; `size_groups` groups distinct inodes by size; `digested` hashes only size groups with `inos.len() >= 2`; representative is `group[0]`; cache lookup is `group.iter().find_map(|path| cache.get(*path).copied())`; merge iterates `path_inos` in chain order (`src/hld.rs:94`), so `dup[0]` is first occurrence. `update_cache` unchanged, empty-file exclusion and error propagation preserved.
- **Test quality:** 2 new tests plus the modified `unreadable_file`. `unique_sizes_are_not_hashed` checks no digest and `0 B saved ... 0 files`; `hardlink_farm_hashed_once_per_inode` asserts exact digest count 1 for the farm and the other inode, `farm1`/`farm2` not hashed, `debug: hardlinking farm and other`, and linked inodes. Missing: decoy duplicate-pair test, hardlink-farm-alone unique-size test, same-size-different-content test, cache-group reuse/cache-warming test, ordering regression test.
- **Risks:** no decoy test; no cache-group reuse test; hardlink test relies on debug-log format.
- **Verdict:** **accept** (strongest hardlink-farm assertion among spec-compliant branches; add the missing edge/cache tests).

### `perf/top1-size-inode/inkling-2-mini` (`f93b526`, `/home/john/hld-perf/top1-inkling`)

- **Correctness vs spec:** compliant. Vec-based inode groups with `group_idx`; `size_count` counts distinct inodes; `colliding` selects groups with size count `>= 2`; representative is `group[0]`; cache lookup is `group.iter().find_map(|path| cache.get(*path))`; merge iterates `path_inos` in chain order (`src/hld.rs:98`), so `dup[0]` is first occurrence. `update_cache` unchanged, empty-file exclusion and error propagation preserved.
- **Test quality:** 3 new tests plus the modified `unreadable_file`. `unique_size_corpus_no_digest` checks `0 B saved ... 0 files` and no digest; `duplicate_pair_still_found` checks digest, saved count, and linking; `hardlink_farm_hashed_once_per_inode` checks digest of `foo` and `baz` (not `bar`), saved `2 files` with `len*2` bytes, and linked inodes. Missing: decoy duplicate-pair test, hardlink-farm-alone unique-size test, same-size-different-content test, cache-group reuse/cache-warming test, ordering regression test.
- **Risks:** the hardlink-farm test asserts pre-Top-2 accounting (`2 files`, `len*2` bytes), which codifies the known buggy accounting (`file_hardlinks` returns `metadata.len() * hardlinks.len()`, `dedup_files += dup.len() - 1` counting already-linked/self-group members). That assertion will conflict with Top 2's honest accounting.
- **Verdict:** **accept** with test adjustment (implementation compliant; remove/relax the accounting assertion).

### `perf/top1-size-inode/nemochonk-maya-m` (`140e2d4`, `/home/john/hld-perf/top1-nemochonk`)

- **Correctness vs spec:** compliant. Vec `inode_groups` with `inode_indices`; `size_counts` counts distinct inodes; `group_digests` returns `Option<Hash>` only when size count `>= 2`; representative is `paths[0]`; cache lookup is `paths.iter().find_map(|path| cache.get(*path).copied())`; merge iterates `path_inos` in chain order (`src/hld.rs:94`), so `dup[0]` is first occurrence. `update_cache` unchanged, empty-file exclusion and error propagation preserved.
- **Test quality:** 2 new tests plus the modified `unreadable_file`. `unique_sizes_are_not_hashed` checks no digest but not `0 B saved`; `hardlink_farm_is_hashed_once_per_inode` runs dry-run and only asserts `stderr.matches("debug: computing digest").count() == 2`; it does not assert the representative path, dedup/linking outcome, or saved count. Missing: decoy duplicate-pair test, hardlink-farm-alone unique-size test, same-size-different-content test, cache-group reuse/cache-warming test, ordering regression test.
- **Risks:** weakest assertions; count-only test could pass without verifying duplicate detection; dry-run does not verify real linking.
- **Verdict:** **accept** (implementation compliant; tests need strengthening).

### `perf/top1-size-inode/deepseek-1214` (`02487a8`, `/home/john/hld-perf/top1-deepseek`)

- **Correctness vs spec:** mostly compliant, but **violates chain-order preservation**. Groups by inode in a `HashMap`, tracks `inode_order`; `size_counts` counts distinct inodes; `group_digests` returns `Option<Hash>` only when size count `>= 2`; representative is `paths[0]`; cache lookup is `paths.iter().find_map(|path| cache.get(*path).copied())`; error propagation and `update_cache` unchanged. Merge iterates `inode_order` and expands all paths of each inode group (`src/hld.rs:91`), not `path_inos` chain order. For interleaved inodes (e.g. `A1, B1, A2` with the same digest), result order becomes `A1, A2, B1` instead of `A1, B1, A2`. `dup[0]` remains the earliest path (first-occurrence inode order), but `dup[1..]` order differs; spec explicitly requires `chain(caches, paths)` order preserved.
- **Test quality:** 3 new tests plus the modified `unreadable_file`. `unique_size_files_are_not_hashed` checks `0 B saved ... 0 files` and no digest; `duplicate_pair_found_while_unique_size_not_hashed` has a decoy and checks digest/saved/linking; `hardlink_farm_hashed_once_per_inode` uses a different-content `other`, checks digest of `farm_a` and `other` and not `farm_b`/`farm_c`, but does not assert dedup/linking outcome or saved count. Missing: hardlink-farm-alone test, same-size-different-content pair test, cache-group reuse/cache-warming test, ordering regression test.
- **Risks:** ordering deviation; weak hardlink outcome assertion; no ordering test.
- **Verdict:** **needs-work** (fix merge order to iterate `path_inos`).

### `perf/top1-size-inode/glimmer` (`1329b61`, `/home/john/hld-perf/top1-glimmer`)

- **Correctness vs spec:** mostly compliant, but **violates chain-order preservation**. Vec groups preserve first occurrence; `size_counts` counts distinct inodes; `candidate_groups` filters groups with size count `>= 2`; representative is `paths[0]`; cache lookup is `paths.iter().find_map(|path| cache.get(*path).copied())`; error propagation and `update_cache` unchanged. Expansion iterates `candidate_groups` (inode-group order) and pushes all paths per group (`src/hld.rs:93`), not `path_inos` chain order. Interleaved inode groups reorder the same way; `dup[0]` is still the earliest path, but `dup[1..]` order differs. Spec violation.
- **Test quality:** strongest suite: 5 new tests plus the modified `unreadable_file`. `unique_sizes_are_not_hashed`; `only_size_colliding_files_are_hashed` with unique-size decoys; `same_size_different_content_is_not_deduplicated`; `hardlink_farm_is_hashed_once_per_inode` checks digest count 2, representative/other digests, `second`/`third` not hashed, and linked inodes; `hardlink_farm_alone_is_not_hashed` checks a unique-size farm is not hashed and `0 B saved ... 0 files`. However, the hardlink-farm test asserts `3 files` saved, codifying pre-Top-2 buggy accounting.
- **Risks:** ordering deviation; buggy accounting assertion; debug-log count fragility.
- **Verdict:** **needs-work** (fix expansion order; adjust the accounting assertion).

## Cross-branch comparison

- **Best implementation:** glimmer has the strongest test suite, covering two edge cases the others miss — a hardlink farm alone with a unique size must not be hashed, and same-size different-content files must be hashed but not deduplicated. Among spec-compliant branches, qwen3.8 has the strongest hardlink-farm assertion (exact digest counts, hardlinking outcome, linked inodes) and qwen4 has the decoy duplicate-pair test. qwen4, qwen3.8, inkling, and nemochonk preserve chain order; deepseek and glimmer do not.
- **Common defects:**
  1. **Ordering deviation (deepseek, glimmer):** merge/expansion walks inode-group order instead of `path_inos` chain order. `dup[0]` survives, but `dup[1..]` is reordered for interleaved inodes, violating the spec's explicit chain-order requirement.
  2. **Pre-Top-2 accounting assertions (inkling, glimmer):** hardlink-farm tests assert saved `2 files` / `3 files` and `len*2` bytes, codifying `file_hardlinks`' unconditional `metadata.len() * hardlinks.len()` and `dedup_files += dup.len() - 1` accounting that counts already-linked/self-group members. These assertions will break when Top 2 lands.
  3. **Missing edge tests in 5/6:** hardlink-farm-alone unique-size (only glimmer), same-size-different-content (only glimmer); decoy unique-size duplicate-pair test missing in qwen3.8, inkling, nemochonk.
  4. **Weak outcome assertions:** nemochonk's hardlink test only counts digest occurrences; qwen4/deepseek hardlink tests do not assert dedup/linking outcome; nemochonk's unique-size test does not assert `0 B saved`.
  5. **Cache-group reuse/cache-warming untested:** no branch adds a test that a cached digest from any path serves an entire inode group, or that a unique-size `-c` path still gets hashed in `update_cache` (cache-warming exemption) while being excluded from duplicate candidates. Existing cache tests pass in all six.
  6. All branches correctly leave `update_cache` unchanged, but no branch explicitly tests the exemption.

## Consensus pick

**`perf/top1-size-inode/qwen3.8-flash-next`** is closest to the consensus spec and best to build on. It is fully spec-compliant (chain-order preserved, first-occurrence representative, distinct-inode size counting, cache lookup from any path in the group, `update_cache` untouched, error propagation preserved), has the strongest hardlink-farm assertion among compliant branches (exact digest counts, hardlinking outcome, linked inodes), and does not lock in pre-Top-2 accounting. Runner-up: **qwen4-35b** (compliant and has the decoy duplicate-pair test, but weaker hardlink-farm outcome assertion). Glimmer has the best test coverage but needs the ordering fix first; deepseek also needs the ordering fix; inkling is compliant but asserts buggy accounting; nemochonk is compliant but has weak assertions.

## Required adjustments (prioritised, concrete)

1. **Fix ordering in deepseek and glimmer.** Replace merge/expansion over `inode_order`/`candidate_groups` with a loop over `path_inos` in `chain(caches, paths)` order, looking up the digest by inode. Add a regression test with interleaved inodes (e.g. `A1`, `B1`, `A2` sharing a digest, including a cache-first path) asserting result path order equals chain order and `dup[0]` is the first occurrence.
2. **Remove/relax pre-Top-2 accounting assertions in inkling and glimmer.** Assert digest count, representative path, hardlinking/inode outcome; do not assert `2 files`/`3 files` saved or `len*2` bytes until Top 2's honest accounting lands (or mark expected would-link counts explicitly).
3. **Add missing edge tests** to the consensus branch and others: hardlink-farm-alone unique size → no digest, `0 B saved ... 0 files`; same-size different content → both hashed, no dedup, `0 B saved ... 0 files`; decoy unique-size duplicate pair (qwen3.8, inkling, nemochonk); hardlink farm plus a distinct same-content inode → dedup/linking outcome (qwen4, deepseek, nemochonk).
4. **Add cache-group reuse and cache-warming tests.** Warm the cache for one path in a hardlink group (or a cache path as `dup[0]`), verify the cached digest serves the whole inode group without re-hashing; verify a unique-size `-c` path still gets a digest in `update_cache` while being excluded from duplicate candidates.
5. **Strengthen weak assertions.** Nemochonk: assert representative path and dedup outcome, and `0 B saved` in the unique-size test. Qwen4/deepseek: assert linking/inode outcome in the hardlink-farm test.
6. **Build on qwen3.8** and apply adjustments 2–4; if glimmer is chosen for its test suite, apply adjustment 1 first.
