# Final plan — hld speed improvements (coordinator synthesis)

Date: 2026-12-20. Coordinator: Glimmer (`unsloth/glimmer`), also a council
member. Council (6): Qwen4 (`gufo/qwen4-35b`), Qwen3.8 Flash
(`strata/qwen3.8-flash-next`), Inkling (`gufo/inkling-2-mini`),
DeepSeek (`project-maya/deepseek-1214-maya-xs`), NemoChonk
(`project-maya/nemochonk-maya-m`), Glimmer (`unsloth/glimmer`).

Inputs (all immutable, read-only): six `*-initial.md` reviews,
`00-combined-summary.md`, six `critique-*.md`. **All six critiques voted
"accept with changes"** — none rejected the synthesis, and all six
independently caught real errors in it. This plan incorporates those
corrections; where a correction changes a recommendation, it is marked
**[critique-corrected]**.

## 1. Corrections accepted from the critiques (do not re-litigate)

- **Provenance was overstated.** "Consensus" in the summary meant
  multi-reviewer support, not unanimity. Corrected counts: size filter
  4/6 first-class (Qwen3.8, Qwen4, DeepSeek, Glimmer; NemoChonk/Inkling
  did not propose it); inode pre-grouping 5/6 (all but Qwen4, who
  doubted lock *contention* but not the duplicate-hash race); C8
  (HardLink attribute skip) 1/6 (Qwen3.8 only); C9 (unified pass)
  1/6 (Glimmer only); `opt-level` champions 2/6 (Inkling, DeepSeek),
  hedged 2/6 (Qwen4, NemoChonk), measured-null 1/6 (Qwen3.8),
  unknown 1/6 (Glimmer). "Unanimous" guardrails (e.g. `target-cpu=native`)
  were also overstated.
- **Measurements de-conflated.** The 23,513 `statx` figure is the
  500-file run against a 20,500-entry cache; the "+140 % wall time"
  figure is a *separate* 20k-file warm-cache vs no-cache run
  (0.17–0.18 s vs 0.07–0.08 s). The 3.5 `statx`/file figure is the
  duplicate-heavy dedup flow only; a plain 20k run is 2.01/file.
  Cold figures (0.16 s/1 GB, 0.39 s/2.5 GB) used `posix_fadvise(DONTNEED)`
  on NVMe — device-cold and NFS/FUSE behaviour is still unproven.
- **Cache trust: current vs future.** Today non-`-c` paths *cannot*
  hit the persistent cache (`update_cache` returns only `new_digests`
  for current `-c` paths, `src/hld.rs:148`, consulted at :66-70); the
  existing stale-digest hazard is `-c` paths only (path-only key,
  `path.exists()` prune at :118). Returning the whole `live_cache`
  (proposed by Qwen3.8 and Glimmer) is a *new* trust decision that
  requires `(dev,ino,size,mtime)` validation first — DeepSeek warned
  explicitly against returning it blindly.
- **C8 justification corrected.** Skipping `restore_file_attributes`
  for HardLink does **not** "preserve" attributes: the destination
  currently gets its *own* old metadata written onto the shared
  inode (`:182` → `:187` → `:190`/`:204-210`), which mutates
  `dup[0]`'s mtime/mode. Skipping it instead makes the *source*
  (`dup[0]`) authoritative. This is a policy decision, not a free
  2-syscall win. **[critique-corrected]**
- **Accounting fix is two counters, not one.** `:201`
  (`metadata.len() * hardlinks.len()`, unconditional) *and* `:158`
  (`dedup_files += dup.len() - 1`) both count already-linked /
  cross-device / self-group members. Dry-run policy must be chosen
  explicitly ("would link" vs "linked"). **[critique-corrected]**
- **Size filter needs cache semantics.** Cache-warming paths must stay
  exempt (a unique-size `-c` file must still be hashed or the cache
  never warms), buckets must count *distinct inodes*, and cache paths
  must remain possible `dup[0]` targets (`tests/tests.rs:165-234`).
- **Other accepted points:** corrupt cache silently becomes empty
  (`:107` `unwrap_or_default()`); dry-run still creates cache dir/lock
  (`:94-98`); `--clear-cache` with no `-c` paths currently does nothing
  useful; `cache_path.parent().unwrap()` (`:94`) panics on a bare
  filename; `glob` uses `symlink_metadata` (:220) while the metadata
  loop uses `fs::metadata` (:52) — carrying metadata across phases
  must state which one; `update_cache`'s digest loop is *already*
  `par_iter` (do not parallelise it further); C2 as scoped does not
  fix inode double-hashing inside `update_cache` (:124-132).

## 2. Options — pros / cons

### Option A — Incremental, semantics-preserving first (RECOMMENDED)
Land separable wins, then one metadata-pipeline rewrite, cache redesign
last. This is the path the top 3 below implement.

| Pros | Cons |
|---|---|
| Each step is independently testable and revertible; C1/C2/C3 share one metadata representation if done together | The C9-vs-incremental fork must be decided *before* the pipeline rewrite, or work is thrown away (all 6 critiques) |
| Preserves `dup[0]` / cache-first behaviour and test expectations except where a decision is explicit | Cache validation (C7) still waits; stale `-c` digests remain a documented contract issue meanwhile |
| Largest measured payoff (size/inode filtering) comes before speculative work | Slower to reach the "one pass" ideal; some plumbing (e.g. accounting) is touched twice if C9 is later chosen |

### Option B — Glimmer's unified pass (C9) as the single big change
One metadata scan; cache-warming and candidate hashing share
inode-deduped hashing; validation reuses the scan; lock only around
read/write; atomic cache write.

| Pros | Cons |
|---|---|
| Eliminates the whole class of double-hash / re-stat / re-prune costs at once; lock-scope and atomic-write fixes fall out free | Single-author proposal (1/6); Qwen3.8 explicitly wanted separate, separately-benchmarked steps |
| Validation is cheap because it reuses the one scan | Highest regression risk in one diff; cache-first `dup[0]`, dry-run and `--clear-cache` semantics are easy to break; no council member has benchmarked the unified shape |
| No throwaway intermediate pipeline | If it stalls, *nothing* lands — no separable wins banked |

### Option C — Quick wins only, defer all structural work
Skip-empty cache, clone removal, `update_reader` A/B, `opt-level` closed
as measured-null, parallel glob/linking/thread-caps deferred.

| Pros | Cons |
|---|---|
| Near-zero risk; shippable in a day | Leaves the two largest measured costs untouched: full hashing of provably-unique files (5,000/5,000 on Qwen3.8's `mixed` fixture) and the inode race (584–693 vs 500 digests) |
| No design fork needed | "Quick wins" here are mostly *not* quick once accounting/attribute semantics are corrected (critiques) |

**Decision:** Option A, with the fork recorded as: *incremental now;
revisit C9 only after the top-3 land and a harness exists to compare.*
`opt-level` is closed (Qwen3.8 measured: no gain, +25 % binary) unless a
cold fixture reopens it. Parallel glob, parallel linking, lock-scope
narrowing and thread caps are deferred behind evidence gates, not
dismissed — parallel linking's rationale is Qwen3.8's real≈dry
measurement plus Glimmer's shared-inode warning, *not* "C3 captures it".

## 3. Sequencing (corrected)

0. **Decide + harness first** (no code on the hot path): record the
   Option A decision, `dup[0]`-determinism rule (preserve first-occurrence,
   cache-first order), dry-run accounting policy, attribute-authority
   policy, `--clear-cache`-with-no-`-c` policy. Add fixtures:
   unique-size, duplicate-pair, already-linked, hardlink-farm,
   large-cache, `-c`∩`FILE` overlap; cold via `posix_fadvise(DONTNEED)`.
1. **Top 3 below** (separable, semantics-explicit).
2. **Cache redesign (C7, or C9 if re-opened):** format versioning,
   loud corrupt-cache failure, eviction bound, validated keys —
   gated on the attribute policy from step 0.
3. **Evidence-gated deferrals:** parallel glob, parallel linking,
   lock scope, thread-count sweep (cheap `-j` sweep on the harness
   first, per Glimmer/Qwen3.8's j1→j32 sys-CPU evidence).

## 4. Top 3 changes (the PR phase implements these, one branch per member)

Each change is specified so six independent implementations can be
compared without coordination. Base: `master` @ `94a6ec6`. Ignore all
other members' branches/PRs. **Give up and report if you judge it
unsound or untestable** — a declined attempt is a valid result.

### Top 1 — Hash only size-colliding, distinct-inode candidates
`src/hld.rs` `find_file_duplicates` only.
- After the existing metadata loop (:50-56), group paths by `(dev,ino)`
  (first occurrence wins, `chain(caches, paths)` order preserved), then
  group distinct inodes by size. Hash a representative only if ≥2
  *distinct inodes* share its size; expand the digest to every path in
  the inode group. Keep the cache lookup per inode group (any path's
  cached digest may serve the group — only if that path is in the
  returned cache map, as today).
- Cache-warming exemption: do **not** change `update_cache` hashing;
  a unique-size `-c` path still gets its digest there. Do not apply
  the size filter inside `update_cache`.
- Preserve: empty-file exclusion, `dup[0]` = first occurrence,
  error propagation. No prefix hashing (Qwen3.8-only, gate on data).
- Tests: unique-size corpus → no `computing digest` for unique sizes;
  duplicate pairs still found; hardlink-farm hashed once per inode;
  existing cache tests pass.

### Top 2 — Honest link accounting + HardLink attribute policy + single stat
`src/hld.rs` `hardlink_deduplicate` / `file_hardlinks` only.
- Merge `:174` (`inos`) and `:182` (`dest_metadata`) into **one**
  `fs::metadata` call per hardlink; move that call inside the
  `!dry_run` branch's needs only as required (dry-run must not stat
  for attribute restore it will never do).
- **Attribute policy (explicit):** for `HardLink`, skip
  `restore_file_attributes` — the source (`dup[0]`) is authoritative;
  document this in code/README. Keep restore for `SymLink`/`RefLink`
  (new inode), noting `set_permissions` follows symlinks.
- **Accounting:** `file_hardlinks` returns `(bytes, files)` counting
  only links actually performed (real run) / that *would* be
  performed (dry-run); already-linked and cross-device skips count
  zero. `hardlink_deduplicate` sums those returns instead of
  `dup.len() - 1` / the unconditional `:201` product.
- Tests: already-linked tree reports 0 saved; re-run reports 0;
  dry-run reports would-link counts; `dup[0]` mtime/mode unchanged
  after a real HardLink run.

### Top 3 — Skip cache setup when there are no cache globs
`src/hld.rs` `find_file_duplicates` / `update_cache` only.
- If `caches.is_empty()` and `!config.clear_cache`, return an empty
  digest map without creating the cache dir/lock, locking, or
  deserialising/pruning any cache file.
- If `caches.is_empty()` and `clear_cache`, preserve today's
  behaviour exactly (do not invent a new clearing semantic here);
  record the limitation in the branch description.
- Do not touch pruning/`retain`, buffers, or atomic writes in this
  change (separate, unmeasured items).
- Tests: no-`-c` run with a pre-seeded large cache creates no lock
  file and issues no `path.exists()` pruning; `--clear-cache` and
  normal `-c` runs behave as before; full test suite passes.
