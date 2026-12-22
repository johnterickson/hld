# Independent performance review — hld (model project-maya/deepseek-1214-maya-xs, 2026-12-20)

Scope: read `src/hld.rs`, `src/main.rs`, `src/cli.rs`, `src/strategy.rs`, `src/error.rs`, `Cargo.toml`, `README.md`, and `tests/`. I did not read other files under `perf-review/`, and I did not modify source or existing files. I ran `cargo test --quiet`: 1 + 12 + 9 tests passed, 0 failed. I did **not** run a benchmark or profiler; all impact estimates below are hypotheses, not measured facts.

Citations are repo-relative unless marked `blake3_reg`, which refers to the local crate source at `/home/john/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/blake3-1.8.7/src/lib.rs`.

## Hot path / where time actually goes (with evidence)

- **Globbing is a likely first bottleneck.** `main.rs:32-43` builds recursive globs and calls `glob_to_files` twice (files and caches). `glob_to_files` (`src/hld.rs:212-235`) parallelizes only across glob strings (`213-215`), not inside a glob; `glob::glob` traversal happens in the iterator (`217`). Every matched path is checked with `symlink_metadata` (`219-221`), then results are cloned into a flat `Vec` (`231`), `par_sort`ed (`232`), and `dedup`ed (`233`). With one recursive glob, traversal and metadata checks are sequential. This is likely expensive on large trees, but I did not measure it.

- **Cache update does O(cache entries) stat work and full rewrites.** `update_cache` (`src/hld.rs:92-149`) creates and exclusively locks a lock file (`94-98`), deserializes the whole cache (`103-108`), prunes every entry with `path.exists()` (`113-119`), hashes cache paths not already cached (`124-132`), clones `new_digests` (`134`), and rewrites the entire cache when updated (`137-143`). The lock is held across all of that until `145-146`. Cache entries are keyed by path only (`100-108`, `127-129`), not by `(mtime, size, inode)`; `path.exists()` only tests existence, not content fingerprint (`118`). README explicitly says cached globs must be files guaranteed not to change (`README.md:61-68`). For a large cache, this is a stat-per-entry plus full-serialize cost.

- **Digest/duplicate discovery has a global mutex and sequential metadata.** `find_file_duplicates` (`src/hld.rs:40-90`) collects metadata sequentially (`50-56`), then hashes in parallel (`59-76`). `ino_map` is a `Mutex<HashMap>` (`46`) locked on lookup (`62`) and insert (`71`) for every path. Because the lock is released before `file_digest` (`69`), two threads with the same inode can both miss and hash the same file concurrently. `file_digest` (`21-27`) opens the file and uses `io::copy` (`25`). The final digest map merge is sequential (`79-82`).

- **I traced the cache flow and did not find actual double hashing of cache paths.** `update_cache` computes digests for cache paths (`124-132`) and returns `new_digests` (`148`); `find_file_duplicates` checks `cache.get` before calling `file_digest` (`66-70`). So cache paths are hashed once in `update_cache` and reused. However, cache paths are re-stated in `find_file_duplicates` (`52`) after `update_cache` already did `path.exists()` (`118`), and `update_cache` clones `new_digests` (`134`). Hardlinked paths can be double-hashed due to the `ino_map` race (`62-71`). If `update_cache` were changed to return `live_cache` instead of `new_digests`, stale cache hits for non-cache paths would become possible; that would be a correctness trap.

- **Hardlink phase is sequential and does repeated metadata syscalls.** `hardlink_deduplicate` (`152-168`) loops sequentially over duplicate groups (`156-159`). `file_hardlinks` (`170-202`) loops sequentially over hardlinks (`173-200`), calls `fs::metadata` for the source (`171`), `inos(hardlink)` which calls metadata (`174`), and `dest_metadata` which calls metadata again (`182`). It then removes/links (`184-189`) and restores attributes with `set_symlink_file_times` and `set_permissions` (`204-208`). For many duplicates this is a serial filesystem-syscall path.

- **Build profile is size-oriented, not speed-oriented.** `Cargo.toml:43-48` sets `opt-level = "z"` (`45`), `lto = true` (`46`), `codegen-units = 1` (`47`), and `panic = "abort"` (`48`). `opt-level = "z"` optimizes for binary size and can hurt CPU-bound hot loops. `Cargo.toml:31` enables only `serde` for `blake3`; `mmap` and `rayon` features are not enabled (`blake3_reg/Cargo.toml:41-56`). README claims speed (`README.md:5`) and gives a historical 0.47s example (`README.md:13-17`), but that example is not a measurement I ran.

- **Measured facts from this session:** only `cargo test --quiet` passed (1 + 12 + 9). No runtime, syscall, cache-size, or profiling measurements were taken.

## Ranked suggestions

| # | Suggestion | Evidence (file:line) | Expected impact (estimate) | Effort | Risk |
|---|---|---|---|---|---|
| 1 | Replace `io::copy` in `file_digest` with `blake3::Hasher::update_reader`; optionally enable `mmap`/`rayon` for large files | `src/hld.rs:21-27` (copy at 25); `Cargo.toml:31`; `blake3_reg:1438-1442`, `1471-1473` | High for large files, medium overall | Low-medium | Low-medium |
| 2 | Remove global `Mutex<HashMap>` `ino_map`; group by inode and hash each unique inode once | `src/hld.rs:46`, `62`, `71` | High for many hardlinked/duplicate paths | Medium | Medium |
| 3 | Parallelize metadata collection and reuse metadata across phases; merge duplicate metadata calls | `src/hld.rs:50-56`, `219-221`, `171-182` | Medium-high for many files | Medium | Medium |
| 4 | Change release `opt-level` from `"z"` to `3`; keep LTO/codegen-units=1 | `Cargo.toml:43-48` (45) | Medium-high for CPU-bound hashing/glob | Low | Low |
| 5 | Parallelize glob traversal or replace `glob` crate with `walkdir`/`globwalk` | `src/hld.rs:213-229`; `src/main.rs:32-43` | High for large trees with one recursive glob | High | High |
| 6 | Cache fingerprint validation `(mtime, size, inode)`; replace `path.exists()`-only pruning; avoid full rewrite | `src/hld.rs:100-108`, `113-119`, `127-129`, `137-143`; `README.md:61-68` | Medium-high for large caches | Medium-high | High |
| 7 | Remove clones in cache prune/extend; use larger `BufReader`/`BufWriter` buffers | `src/hld.rs:113-119`, `134`, `107`, `141` | Medium for large caches | Low | Low |
| 8 | Parallelize hardlink groups and merge metadata syscalls in `file_hardlinks` | `src/hld.rs:156-159`, `170-202`, `204-208` | Medium for many duplicates | Medium | Medium-high |
| 9 | Glob post-processing: consume flatten without clone, `Vec` instead of `VecDeque`, `par_sort_unstable` | `src/hld.rs:216`, `231-233` | Low-medium for large path lists | Low | Low |
| 10 | Size prefilter: skip hashing non-cache paths whose size is unique among candidates | `src/hld.rs:50-56`, `59-76` | Medium-high when sizes are diverse | Medium | Low-medium |

## Expanded top suggestions

### 1. Replace `io::copy` with `blake3::Hasher::update_reader` (and optionally mmap/rayon)

**What to change.** In `file_digest` (`src/hld.rs:21-27`), replace `io::copy(&mut file, &mut hasher)` (`25`) with `hasher.update_reader(&mut file).path_ctx(path)?` (`blake3_reg:1471-1473`). Optionally enable `mmap` and `rayon` features on `blake3` (`Cargo.toml:31`) and use `update_mmap`/`update_mmap_rayon` for large files (`blake3_reg:1450-1453`, `1555-1568`). `blake3`'s default `std` feature is enabled unless `default-features = false` (`blake3_reg/Cargo.toml:41`), and `Cargo.toml:31` does not disable it.

**Why it helps.** The blake3 docs state that `std::io::copy` uses an internal 8 KiB buffer, which is too small for AVX-512 (needs 16 KiB), and `update_reader` avoids that limitation (`blake3_reg:1438-1442`). For large files, mmap can be faster than read-based hashing (`blake3_reg:1450-1453`). This directly targets the hashing hot path (`src/hld.rs:25`).

**Risks / correctness traps.** `update_mmap_rayon` uses Rayon internally; calling it inside the outer `par_iter` (`src/hld.rs:59-76`) can oversubscribe cores and hurt performance, especially on spinning disks (`blake3_reg:1560-1568`). Mmap overhead may hurt small files; use a size threshold and benchmark. `update_reader` returns `io::Result`, so map it through `path_ctx` (`src/hld.rs:25`). Enabling `mmap`/`rayon` adds dependencies and changes build behavior.

**How to measure (not run here).** Build release (`cargo build --release`), then time `target/release/hld` on a fixture with large files (e.g. several 100 MB–1 GB files) and on a fixture with many small files. Compare `io::copy` vs `update_reader` vs `update_mmap`/`update_mmap_rayon`; also run with `-j1` and default threads. Do not report numbers until actually measured.

### 2. Remove the global `Mutex<HashMap>` `ino_map` bottleneck

**What to change.** Replace `Mutex<HashMap>` (`src/hld.rs:46`) with pre-grouping by `(dev, ino)` after metadata collection (`50-56`), or use a concurrent map. Compute a digest once per unique inode (cache hit or `file_digest`), then expand the digest to all paths sharing that inode. Alternatively, use Rayon fold/reduce with per-thread maps and merge.

**Why it helps.** Currently every path locks the mutex for lookup (`62`) and insert (`71`). That is a global contention point. Worse, because the lock is released before `file_digest` (`69`), two threads with the same inode can both miss and hash the same file concurrently. Grouping by inode removes the lock and avoids duplicate hashing of hardlinked files.

**Risks / correctness traps.** Cache lookup is per path (`66-70`); if one path in an inode group has a cached digest, using it for all paths in the group is valid only if the cache is valid for that inode. Stale cache entries (see suggestion 6) can propagate. If the same path appears twice due to overlapping globs (`src/main.rs:42-43`), grouping must dedup or preserve behavior. Error handling: a failed hash for one path should not silently drop others.

**How to measure.** Fixture with many hardlinks to the same large file (e.g. N paths sharing one inode) plus many distinct files. Compare default threads vs `-j1`; count `debug: computing digest of` lines (`src/hld.rs:22`) to verify duplicate hashing disappears. Time the digest phase separately if profiling.

### 3. Parallelize metadata collection and reuse metadata across phases

**What to change.** `find_file_duplicates` collects metadata sequentially (`src/hld.rs:50-56`). Collect the combined `caches`/`paths` references first, then `par_iter` metadata. Reuse metadata from `glob_to_files`'s `symlink_metadata` (`219-221`) or store a metadata map keyed by path/inode. In `file_hardlinks`, merge `inos(hardlink)` (`174`) and `dest_metadata = fs::metadata(hardlink)` (`182`) into one metadata call, and reuse source metadata from the earlier phase where safe.

**Why it helps.** Metadata syscalls are repeated: `glob_to_files` does `symlink_metadata` (`219-221`), `find_file_duplicates` does `fs::metadata` (`52`), and `file_hardlinks` does metadata for source (`171`), hardlink inode (`174`), and dest (`182`). For many files, sequential stat calls are a measurable syscall cost; parallelizing and deduplicating them reduces it.

**Risks / correctness traps.** `glob_to_files` uses `symlink_metadata` and excludes symlinks (`220-223`); `find_file_duplicates` uses `fs::metadata` (`52`), which follows symlinks. Reusing `symlink_metadata` could change behavior if symlinks were ever included; preserve the current exclusion. Files can change between phases, so stale metadata reuse must be limited to non-mutating phases or revalidated. Rayon `collect::<Result<Vec<_>>>` error ordering may differ from sequential first-error behavior.

**How to measure.** Fixture with many small files; use `strace -c` or `perf` to count `statx`/`stat` syscalls, and time the metadata phase. Compare before/after; also verify symlink behavior with a symlink fixture.

### 4. Change release profile from `opt-level = "z"` to `opt-level = 3`

**What to change.** In `Cargo.toml:43-48`, change `opt-level = "z"` (`45`) to `opt-level = 3` (or benchmark `2`/`3`), keeping `lto = true` (`46`) and `codegen-units = 1` (`47`).

**Why it helps.** `opt-level = "z"` is size-oriented and can inhibit inlining/vectorization in CPU-bound hot loops such as BLAKE3 hashing (`src/hld.rs:21-27`) and glob/rayon code. README claims the tool is fast (`README.md:5`, `13-17`), so speed-oriented optimization is more appropriate than size optimization.

**Risks / correctness traps.** Binary size increases and compile time may increase; `strip = "symbols"` (`Cargo.toml:44`) still applies. No correctness risk. `panic = "abort"` (`48`) is unrelated to speed.

**How to measure.** Build both profiles (`cargo build --release` with each setting) and time the same fixture; compare binary size. Do not infer speed from profile alone.

### 5. Parallelize glob traversal or replace the `glob` crate

**What to change.** `glob_to_files` (`src/hld.rs:212-235`) parallelizes only across glob strings (`213-215`); a single recursive glob (`main.rs:32-43`) traverses sequentially inside `glob::glob` (`217`). Replace `glob` with a traversal library such as `walkdir`/`globwalk`, or implement parallel directory traversal that preserves `**` semantics and symlink exclusion (`220-223`).

**Why it helps.** For one large recursive root, traversal and per-path `symlink_metadata` (`219-221`) are sequential. Parallel traversal can use cores that are otherwise idle during globbing. This is likely a major cost on large trees, though unmeasured.

**Risks / correctness traps.** Must preserve glob semantics (`README.md:40-47`), symlink exclusion (`220-223`), error behavior (`src/error.rs:10-16`), and deterministic ordering/dedup (`231-233`). Replacing `glob` is high effort and high risk; parallel traversal can change order and duplicate handling. Also `glob_to_files` is called twice (`main.rs:42-43`); overlapping file/cache roots may traverse twice.

**How to measure.** Fixture with a deep tree and many files under one `**/*` glob. Time glob phase vs digest phase; compare `-j1` and default threads. Verify output ordering and symlink handling against existing tests.

### 6. Cache fingerprint validation and avoid `path.exists()`-only pruning/full rewrite

**What to change.** Store a fingerprint alongside each digest in the cache, e.g. `(size, mtime_ns, inode/dev)`; on load, stat each entry once and validate the fingerprint, dropping/recomputing stale entries. Replace `path.exists()` (`src/hld.rs:118`) with that metadata validation. Consider incremental/append-only cache updates or writing only changed entries instead of rewriting the whole map (`137-143`). Add cache format versioning.

**Why it helps.** Current cache is keyed only by path (`100-108`, `127-129`); `path.exists()` (`118`) only checks existence, so a modified file can produce a stale digest. README warns cached files must not change (`README.md:61-68`). For speed, validating with metadata prevents wrong dedup and avoids rehashing valid entries; avoiding full rewrite reduces O(cache size) serialization each update (`137-143`). The stat cost already exists via `path.exists()`; fingerprint validation can reuse it.

**Risks / correctness traps.** Cache format migration; old caches lack fingerprints and must be invalidated or versioned. Mtime precision/coarse timestamps and filesystem differences can cause false invalidation or false validation. Incremental cache updates require careful locking/atomicity; current lock is held across read/prune/hash/write (`94-98`, `145-146`). Stale cache correctness is the main trap: never trust a digest without fingerprint match.

**How to measure.** Fixture with a large cache and many entries; time `update_cache` before/after. Separately test correctness: modify a cached file and verify it is rehashed, not deduped against old digest. Benchmark cache read/write and prune separately.

### 7. Remove clones and enlarge cache I/O buffers

**What to change.** In `update_cache` pruning (`src/hld.rs:113-119`), avoid `par_iter().cloned()` over every entry; use `into_par_iter`/owned filter or sequential filter without cloning. Avoid `new_digests.clone()` (`134`) by restructuring ownership (or serialize a merged map without cloning keys). Use `BufReader::with_capacity(...)` (`107`) and `BufWriter::with_capacity(...)` (`141`) with larger buffers (e.g. 64 KiB) for cache read/write.

**Why it helps.** Current prune clones every `PathBuf`/`Hash` before filtering (`115-117`), and `live_cache.extend(new_digests.clone())` clones the whole new-digest map (`134`). `BufReader::new`/`BufWriter::new` (`107`, `141`) use default small buffers; larger buffers reduce read/write syscalls for large caches. These are low-risk memory/I/O wins.

**Risks / correctness traps.** Ownership restructuring must still return `new_digests` (`148`) for `find_file_duplicates` cache lookup (`66-70`). Do not return `live_cache` blindly: it may contain stale entries for paths not in current cache globs. Parallel `collect` into `HashMap` must preserve error handling.

**How to measure.** Fixture with a large cache file; time `update_cache` read/write/prune; measure memory. Verify cache contents and tests (`tests/tests.rs:165-234`) still pass.

### 8. Parallelize hardlink groups and merge metadata syscalls

**What to change.** `hardlink_deduplicate` (`src/hld.rs:152-168`) loops sequentially over groups (`156-159`); parallelize disjoint duplicate groups with Rayon and reduce `dedup_size`/`dedup_files`. In `file_hardlinks` (`170-202`), merge `inos(hardlink)` (`174`) and `dest_metadata` (`182`) into one metadata call; reuse metadata from earlier phases where safe. Do not parallelize hardlinks *within* a group because attribute restore touches shared inode metadata (`204-208`).

**Why it helps.** For many duplicates, remove/link/symlink/reflink (`184-189`) and attribute restore (`204-208`) are serial. Parallelizing disjoint groups uses cores for filesystem operations. Merging metadata calls removes one stat per hardlink (`174`, `182`).

**Risks / correctness traps.** Groups are disjoint by digest, but verify no path appears in multiple groups and no shared inode across groups; different digest groups cannot share an inode, but stale cache/digest bugs could violate that. Attribute restore on a hardlink changes shared inode attributes (`204-208`); parallelizing within a group is unsafe. Current `file_hardlinks` returns `metadata.len() * hardlinks.len()` (`201`) even when `hinode == inode` or devices differ (`175`), so reported saved bytes can be wrong; parallel reduce would preserve that bug. Filesystem races and error handling need care.

**How to measure.** Fixture with many duplicate files/groups; time hardlink phase; use `strace -c` for syscall counts. Verify hardlink/symlink/reflink tests (`tests/tests.rs:46-67`, `318-345`) and dry-run behavior (`tests/tests.rs:69-104`).

### 9. Optimize glob post-processing

**What to change.** In `glob_to_files` (`src/hld.rs:212-235`): use `Vec` instead of `VecDeque` (`216`), consume `res.into_iter().flatten().collect()` instead of `res.iter().flatten().cloned()` (`231`), and use `par_sort_unstable` (`232`) if deterministic tie order is not required; keep `dedup` (`233`).

**Why it helps.** `res.iter().flatten().cloned()` clones every `PathBuf` (`231`); `VecDeque` adds overhead (`216`); stable `par_sort` (`232`) costs more than unstable sort. For large path lists this reduces allocation/comparison work.

**Risks / correctness traps.** `par_sort_unstable` still yields sorted unique paths, so `dedup` works, but tie order for equal paths may change; duplicates are removed anyway. Source selection for hardlinks depends on path order (`dup[0]` at `src/hld.rs:157`), and README TODO asks which duplicate to keep (`README.md:211-212`). If deterministic source selection matters, verify ordering; otherwise unstable sort is fine. Removing sort entirely would break `dedup` adjacency and determinism.

**How to measure.** Fixture with many paths; time glob post-processing; verify dedup and deterministic output. Compare `par_sort` vs `par_sort_unstable`.

### 10. Size prefilter for non-cache paths

**What to change.** After metadata collection (`src/hld.rs:50-56`), count file sizes among all candidate paths. For non-cache paths, skip `file_digest` (`69`) if their size occurs only once among candidates; still hash cache paths (`124-132`) because cache needs digests, and hash paths whose size occurs at least twice. Keep inode/cache handling intact.

**Why it helps.** Duplicates must have equal size; a file whose size is unique among candidates cannot have a duplicate. This avoids hashing unique-size non-cache files, reducing hashing work (`59-76`) when sizes are diverse. If most files share sizes, benefit is small.

**Risks / correctness traps.** Metadata can change between collection and hashing; current code already has that race. Cache paths still need digests even if size is unique (`124-132`). Hardlinks share inode; grouping must not skip a path that is hardlinked to a cache path. Empty files are already excluded (`53`). If a non-cache path has a cached digest from an old cache, current code does not use it unless it is in current cache globs (`66-70`, `148`); size prefilter must preserve that.

**How to measure.** Fixture with many files of distinct sizes vs many files of identical sizes; time digest phase. Verify duplicates still found and cache entries still written.

## Quick wins vs structural changes

**Quick wins (low effort, low risk):**
- Suggestion 1: `update_reader` instead of `io::copy` (`src/hld.rs:25`; `blake3_reg:1438-1442`).
- Suggestion 4: `opt-level = 3` (`Cargo.toml:45`).
- Suggestion 7: remove cache clones and enlarge cache buffers (`src/hld.rs:113-119`, `134`, `107`, `141`).
- Suggestion 9: glob post-processing (`src/hld.rs:216`, `231-233`).
- The metadata merge in Suggestion 8 (`src/hld.rs:174`, `182`) is a quick win even if parallel hardlinking is deferred.

**Structural changes (higher effort/risk):**
- Suggestion 2: inode grouping to remove `Mutex` contention (`src/hld.rs:46`, `62`, `71`).
- Suggestion 3: parallel/reused metadata (`src/hld.rs:50-56`, `219-221`, `171-182`).
- Suggestion 5: replace/parallelize glob traversal (`src/hld.rs:213-229`, `src/main.rs:32-43`).
- Suggestion 6: cache fingerprint/incremental cache (`src/hld.rs:100-108`, `113-119`, `137-143`).
- Suggestion 8: parallel hardlink groups (`src/hld.rs:156-159`, `170-202`).
- Suggestion 10: size prefilter (`src/hld.rs:50-56`, `59-76`).
- Reducing cache lock duration (`src/hld.rs:94-98`, `145-146`) is also structural and needs concurrency correctness review.

## What NOT to do / false optimizations

- **Do not enable `update_mmap_rayon` unconditionally inside the outer `par_iter`.** Nested Rayon can oversubscribe cores and hurt performance on spinning disks (`blake3_reg:1560-1568`; outer parallelism at `src/hld.rs:59-76`). Use a size threshold and measure.
- **Do not replace BLAKE3 with a cheap non-cryptographic hash.** README emphasizes low collision chance (`README.md:27-29`); a collision would cause incorrect dedup/hardlinking.
- **Do not skip hashing for same-size files.** Size prefilter is only safe for unique sizes; same-size files can differ in content (`src/hld.rs:59-76`).
- **Do not treat `path.exists()` as cache validation.** It only tests existence (`src/hld.rs:118`), not mtime/size/inode; stale digests are a correctness trap (`README.md:61-68`).
- **Do not remove sorting/dedup blindly.** `dedup` relies on sorted adjacency (`src/hld.rs:232-233`); source selection depends on path order (`157`; `README.md:211-212`). Use `par_sort_unstable` only if tie order is acceptable.
- **Do not parallelize attribute restore within one duplicate group.** Hardlink attribute restore touches shared inode metadata (`src/hld.rs:204-208`).
- **Do not assume the README's 0.47s example is a current benchmark.** It is a historical example (`README.md:13-17`), not a measurement I ran.
- **Do not change `update_cache` to return `live_cache` without fingerprint validation.** That would expose stale cache entries for non-cache paths (`src/hld.rs:100-108`, `127-129`, `148`).

## Open questions / unknowns needing profiling

- **Actual phase distribution is unknown.** I did not profile; need `perf record`/`strace -c`/`hyperfine` to separate glob traversal, cache prune/serialize, metadata syscalls, hashing, and hardlink syscalls.
- **Filesystem and cache state matter.** Page-cache warm vs cold, SSD vs spinning disk, mmap vs read (`blake3_reg:1450-1453`, `1560-1568`), and cache hit rate are unknown.
- **SIMD/AVX-512 availability and buffer size effect** are unknown; `update_reader` benefit depends on platform (`blake3_reg:1438-1446`).
- **Cache size, stale-entry rate, and overlap between cache/file globs** are unknown; `main.rs:42-43` calls globbing twice.
- **Number of hardlinks/duplicates and attribute-restore cost** are unknown (`src/hld.rs:170-208`).
- **Rayon pool size and nested parallelism behavior** are unknown (`src/main.rs:25-30`, `src/hld.rs:59-76`).
- **Lock contention under concurrent `hld` runs** is unknown (`src/hld.rs:94-98`, `145-146`).
- **Whether deterministic source selection is required** is unresolved (`README.md:211-212`, `src/hld.rs:157`).
- **Cache format migration and mtime precision** need validation before fingerprinting (`src/hld.rs:100-108`, `127-129`).
- **`glob` replacement semantics** need verification against `**` and symlink exclusion (`README.md:40-47`, `src/hld.rs:220-223`).
- **I traced no double hashing of cache paths in the current flow** (`src/hld.rs:124-132`, `148`, `66-70`), but hardlinked paths can double-hash via the `ino_map` race (`62-71`); verify with debug logs.
- **`Path::exists` behavior on symlinks/permissions** is not verified here; cache pruning uses it (`src/hld.rs:118`).
