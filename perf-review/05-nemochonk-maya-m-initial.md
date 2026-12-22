# Independent performance review — project-maya/nemochonk-maya-m — 2026-12-20

Scope: `src/hld.rs`, `src/main.rs`, `src/cli.rs`, `src/strategy.rs`, `src/error.rs`, `Cargo.toml`, `README.md`, and the integration tests. No source files were changed. Performance observations below are code-derived unless explicitly marked as measured. Validation run: `cargo test --release --locked` passed 1 unit test, 12 integration tests, and 9 CLI tests (22 total). No runtime benchmark, profiling run, or syscall trace was performed; impact ratings are estimates, not measurements.

## Hot path / where time actually goes (with evidence)

### Phase map (static evidence, not a profile)

1. **Glob expansion and file selection.** `main` constructs recursive globs, expands file and cache globs separately, and then starts deduplication (`src/main.rs:32-46`). `glob_to_files` parallelizes only across the input glob strings; each individual glob is iterated sequentially, and every yielded path gets a `symlink_metadata` call to filter regular files (`src/hld.rs:212-230`). The combined paths are sorted and deduplicated (`src/hld.rs:231-233`). Thus a single recursive root does not get parallel directory traversal merely because Rayon is present (`src/main.rs:32-43`, `src/hld.rs:213-230`).
2. **Cache setup is unconditional.** `find_file_duplicates` calls `update_cache(config, caches)` even when `caches` is empty (`src/hld.rs:40-47`). `update_cache` creates the cache directory and lock file, takes an exclusive lock, deserializes the cache, and stats every cached path while pruning dead entries (`src/hld.rs:92-119`). It then hashes missing cache paths and may serialize the whole map (`src/hld.rs:123-142`). Consequently, even a no-`--cache` invocation can pay bincode, lock, and whole-cache pruning costs (`src/main.rs:42-46`, `src/hld.rs:47,92-119`).
3. **Metadata collection is serial.** After cache setup, the combined cache and target paths are visited in a plain `for` loop; each path gets `fs::metadata`, and empty files are discarded (`src/hld.rs:49-56`). Only the subsequent digest loop is parallel (`src/hld.rs:58-76`). This is a likely bottleneck for many small files or metadata-bound filesystems, although no timing data was collected.
4. **Digesting is parallel, but has redundant-work and synchronization risks.** Each non-empty path consults a shared `Mutex<HashMap>` keyed by `(dev, ino)`, then consults the returned path-keyed cache, and only then calls `file_digest` (`src/hld.rs:46,59-76`). `file_digest` opens the file and streams it through `io::copy` into BLAKE3 (`src/hld.rs:21-26`). The hash is performed outside the mutex, so the mutex is not held during file I/O (`src/hld.rs:62-71`). However, the check-then-hash-then-insert sequence allows two threads with the same inode to both miss and hash it (`src/hld.rs:62-71`). Cache setup also hashes cache paths independently, without an inode map (`src/hld.rs:123-132`).
5. **Linking is serial and repeats metadata/attribute work.** Duplicate groups are processed in a plain loop (`src/hld.rs:152-159`). For each group, the representative is statted; each other path is statted through `inos`, and a path needing a link is statted again for `dest_metadata` (`src/hld.rs:170-182`, `src/hld.rs:237-243`). Actual removal, linking, timestamp restoration, and permission restoration then occur per path (`src/hld.rs:183-190`, `src/hld.rs:204-209`). This phase can matter for duplicate-heavy, small-file workloads even when hashing is parallelized.

### Likely bottleneck by workload (not measured)

- **Cold or uncached large files:** file open/read and BLAKE3 work are the direct hot path (`src/hld.rs:21-26,59-76`). Disk/I/O may dominate CPU hashing; that must be established with a profile.
- **Large warm cache:** whole-cache bincode deserialization, `path.exists()` pruning, and possible whole-map serialization can dominate before hashing (`src/hld.rs:100-119,137-142`). This cost is paid even with no current cache globs (`src/hld.rs:47,92-119`).
- **Many small files:** the serial metadata pass, glob-time `symlink_metadata`, cache-time `path.exists`, mutex operations, and per-file allocations are more plausible than BLAKE3 CPU time (`src/hld.rs:50-76,113-119,219-223`).
- **Duplicate-heavy trees:** the serial linking loop and repeated stat/attribute syscalls become important (`src/hld.rs:156-159,170-209`).

### Cache double-hashing caveat

A blanket claim that `update_cache` always double-hashes ordinary cache hits is **not supported by this code**. `new_digests` is populated for every current cache path, using `live_cache.get(path)` on a hit, and is returned to `find_file_duplicates` (`src/hld.rs:123-132,148`); the latter consults that map before calling `file_digest` (`src/hld.rs:66-70`). The warm-cache integration test also expects no second `computing digest` log for the cached file (`tests/tests.rs:201-230`). The concrete redundant-work cases are the inode check/insert race and the separate, inode-unaware hashing of missing cache paths when multiple paths share an inode (`src/hld.rs:62-71,123-132`).

## Ranked suggestions — table: # | Suggestion | Evidence (file:line) | Expected impact | Effort | Risk

| # | Suggestion | Evidence (file:line) | Expected impact | Effort | Risk |
|---|---|---|---|---|---|
| 1 | Skip cache setup entirely when no cache globs are requested (except explicit cache clearing). | `src/hld.rs:47,92-119`; `src/main.rs:42-46` | High for large warm caches on no-cache runs | Low | Low; preserve `--clear-cache` semantics |
| 2 | Carry/reuse metadata and remove repeated stat calls across glob, cache, find, and link phases. | `src/hld.rs:50-56,118,171-182,219-223,238-243` | High for many-small-file/metadata-bound runs | Medium | Medium; stale metadata before mutation |
| 3 | Make inode digest computation exactly-once and reduce shared-map contention. | `src/hld.rs:46,59-76,123-132` | High for hardlink-heavy workloads; lock cost for small files | Medium | Medium/high; races and ordering |
| 4 | Avoid whole-cache bincode/prune/rewrite costs on every active-cache run. | `src/hld.rs:100-119,137-142` | High for large caches | Medium | Medium; format and concurrent writers |
| 5 | Parallelize metadata collection and directory/glob traversal within a root. | `src/hld.rs:51-56,213-230`; `src/main.rs:32-43` | High for one-root recursive trees and many small files | Medium/high | Medium; glob semantics and determinism |
| 6 | Use an explicit buffered digest read loop and benchmark buffer sizes. | `src/hld.rs:21-26,69,123-130` | Medium for cold/large files; unverified | Low | Low; buffer memory and digest equivalence |
| 7 | Tune Rayon thread count and consider parallelizing independent link work. | `src/main.rs:25-30`; `src/hld.rs:59-76,156-159,170-200`; `README.md:109-115` | Medium; strongly workload-dependent | Low/medium | Medium; oversubscription and link races |
| 8 | Validate path-only cache entries with metadata if cached files may change. | `src/hld.rs:66-70,127-129`; `README.md:59-68` | Correctness first; conditional speed benefit | Medium | High if immutability is contractual |
| 9 | Benchmark `opt-level = "3"` instead of `"z"` for release builds. | `Cargo.toml:43-48` | Low-medium; potentially material for CPU-bound work | Low | Low; binary size/build time |
| 10 | Remove avoidable clones and allocations in cache and glob flattening. | `src/hld.rs:113-118,134,230-233` | Low-medium for large path/cache sets | Low | Low; preserve order and deduplication |

## Ranked suggestions — expanded

### 1. Skip unused cache machinery

**What to change:** Add an early path for `caches.is_empty()` that returns an empty digest map without creating directories, taking the lock, deserializing bincode, or pruning entries. Preserve the existing `--clear-cache` path when cache paths are present; if clearing an existing cache with no cache paths is intended, specify that behavior separately (`src/cli.rs:24-26`, `src/hld.rs:47,92-119`).

**Why it helps:** The current call is unconditional, so a command with no `--cache` can still deserialize and stat a large cache (`src/hld.rs:47,100-119`). Avoiding that work is the clearest low-risk speed win for no-cache invocations.

**Risks/correctness traps:** Cache clearing, dry-run behavior, and concurrent processes may rely on the lock. Preserve explicit clearing and define whether dry-run should create lock/cache files; those side effects are currently visible in `update_cache` (`src/hld.rs:94-98,137-146`). Do not skip a lock needed to protect a real cache update.

**Measure (proposed):** On a disposable fixture with a large warm cache, run `target/release/hld --dry-run -C <cache-path> <target-glob>` without `--cache`, before and after the early return. Compare `/usr/bin/time -f '%e %U %S'` and `strace -c -f -e trace=%file` output. Repeat with an empty cache to establish the fixed overhead.

### 2. Reuse metadata instead of repeatedly stating paths

**What to change:** Produce a metadata-bearing work item during globbing or the initial metadata pass, and carry `(dev, ino, len, mtime, permissions)` as needed through digest and link phases. In particular, replace the second `fs::metadata(hardlink)` with the metadata already obtained by `inos`, and avoid re-statting the representative (`src/hld.rs:50-56,171-182,238-243`). Cache pruning's `path.exists()` is another separate metadata operation (`src/hld.rs:113-119`).

**Why it helps:** A path can currently be inspected by glob `symlink_metadata`, cache `path.exists`, the initial `fs::metadata`, and one or two link-phase metadata calls (`src/hld.rs:50-56,118,171-182,219-223`). Removing redundant syscalls is especially valuable when files are small and hashing is not the dominant cost.

**Risks/correctness traps:** Metadata can change between phases. Do not use stale metadata to skip a required re-hash or to remove/relink a path without revalidation; inode, size, and mtime checks should be made immediately before mutation (`src/hld.rs:62-71,170-190`). Preserve the current deterministic path ordering when changing collection (`src/hld.rs:79-89,231-233`).

**Measure (proposed):** Use a fixture with 100k small files and a duplicate-heavy subset. Compare `strace -c -f -e trace=%file` syscall counts and `/usr/bin/time` with `-j1` first, then with the normal thread count. Include both cached and uncached variants because cache pruning adds another stat (`src/hld.rs:113-119`).

### 3. Make inode digest computation exactly-once; reduce mutex contention

**What to change:** Use a two-phase design that groups paths by `(dev, ino)` before hashing, or per-inode synchronization/sharded state, so only one thread hashes an inode. Apply the same inode-aware scheduling to cache setup, which currently hashes each missing cache path independently (`src/hld.rs:123-132`). Reduce lookup/insert contention without holding the mutex during file I/O (`src/hld.rs:46,59-76`).

**Why it helps:** The current check, hash, and insert are separate operations; two threads can both miss and read the same inode (`src/hld.rs:62-71`). Hardlink-heavy inputs make that redundant I/O likely. The shared mutex also serializes every lookup and insertion, even though hashing itself is outside the critical section (`src/hld.rs:46,62-71`).

**Risks/correctness traps:** A single lock around `file_digest` would serialize all hashing and is a regression, not a fix (`src/hld.rs:62-71`). Cache hits and path-specific digests must remain consistent, and concurrent inode grouping must not change which path is selected as `dup[0]` (`src/hld.rs:66-81,156-157`). Files changing during a run need revalidation.

**Measure (proposed):** Build a fixture with many hardlinks to one inode plus many distinct small files. Use `--log-level debug --dry-run` and count `computing digest` messages (the log is emitted in `file_digest`, `src/hld.rs:21-22`) with `-j1` and `-jN`; separately measure wall time and reads with `strace -c -f -e trace=read`. Logging can perturb timing, so use it for work counts, not as the sole benchmark.

### 4. Scale cache loading, pruning, and serialization

**What to change:** For active caches, avoid collecting into a `Vec` and cloning every entry solely to parallel-filter it (`src/hld.rs:113-119`). Consider lazy pruning of unrelated entries, consuming the map with `into_par_iter`, and avoiding a whole-map rewrite when only a small subset changed (`src/hld.rs:134-142`). For very large caches, evaluate an indexed/append-only or fixed-width representation instead of whole-map bincode; keep the lock only around operations that require it (`src/hld.rs:92-98,137-146`).

**Why it helps:** When a cache file exists, bincode deserializes the whole map on every non-clear run, `path.exists()` stats every historical entry, and an update serializes the whole live map (`src/hld.rs:100-119,137-142`). The exclusive lock is held across digest computation and serialization, so it can also serialize concurrent invocations (`src/hld.rs:98,123-146`). These are structural costs, not evidence that BLAKE3 is slow.

**Risks/correctness traps:** Changing the cache format needs compatibility/migration handling. Concurrent writers require atomic replacement or a merge protocol; simply shortening the lock can lose updates (`src/hld.rs:98,134-146`). `deserialize_from(...).unwrap_or_default()` silently turns a corrupt cache into an empty one and can cause a full rehash (`src/hld.rs:103-108`); do not hide that failure mode while optimizing.

**Measure (proposed):** Use caches of roughly 10k, 100k, and 1M entries. Time a no-op warm run and a run adding one new cached file; compare `/usr/bin/time` and `strace -c -f -e trace=openat,read,write`. Use `perf record`/`perf report` to determine whether bincode CPU or metadata syscalls dominate before choosing a new format.

### 5. Parallelize metadata collection and traversal within a root

**What to change:** Replace the plain metadata `for` loop with an indexed parallel collection that preserves cache-before-target ordering (`src/hld.rs:49-56`). For globbing, parallelize directory iteration within each glob, or use a `read_dir`-based walker with `DirEntry::file_type` where the existing glob semantics permit (`src/hld.rs:213-230`). Recursive mode currently creates one `**/*` glob per root (`src/main.rs:32-43`), so a single root gets no intra-glob parallelism.

**Why it helps:** Metadata syscalls are serial in the initial pass, and glob iteration is serial within each input glob (`src/hld.rs:51-56,217-228`). This can improve many-small-file and deep-tree workloads without changing the hashing algorithm.

**Risks/correctness traps:** `glob` `**` behavior, symlink handling, error ordering, and deterministic representative selection are semantic constraints (`src/hld.rs:79-89,217-233`). `DirEntry::file_type` may avoid a stat on some filesystems but is not a universal guarantee. Avoid unordered `par_bridge` collection if it changes link choice.

**Measure (proposed):** Use one root containing many subdirectories and small files, with `-j1` versus `-jN`. Compare `/usr/bin/time` and `strace -c -f -e trace=%file`; if later instrumentation is allowed, time glob completion separately from metadata and hashing.

### 6. Use an explicit buffered digest read loop

**What to change:** Replace the generic `io::copy(&mut file, &mut hasher)` with a reusable buffer and `File::read` followed by `hasher.update(&buffer[..n])`, benchmarking several buffer sizes (for example 256 KiB and 1 MiB) (`src/hld.rs:21-26`). Keep error context on open/read failures as the current code does (`src/hld.rs:23-25`, `src/error.rs:28-39`).

**Why it helps:** The current code delegates the copy loop to `io::copy` and does not specify a buffer size (`src/hld.rs:23-25`). An explicit loop can reduce copy overhead and control read chunk size. This is a hypothesis to test, not a claim that `io::copy` is already the bottleneck.

**Risks/correctness traps:** The resulting BLAKE3 digest must be identical for every input, and interrupted reads/errors must be handled correctly. A large buffer multiplied by Rayon threads increases memory use; too many threads can also hurt disk throughput (`src/hld.rs:59-76`).

**Measure (proposed):** Use large files with cold and warm page cache, run `-j1` and the normal thread count, and compare `/usr/bin/time` plus `strace -c -f -e trace=read`. Verify identical duplicate groups/digest logs against the current implementation before accepting a buffer change.

### 7. Tune Rayon and parallelize independent link work

**What to change:** Benchmark `-j1`, `-j2`, `-j4`, and the default thread count rather than assuming all cores are optimal (`src/main.rs:25-30`, `README.md:109-115`). After that, consider parallelizing independent duplicate groups or link operations, while retaining a safe sequential fallback (`src/hld.rs:156-159,170-200`).

**Why it helps:** Hashing is already parallel (`src/hld.rs:59-76`), but the linking loop is serial and performs blocking metadata and mutation syscalls (`src/hld.rs:156-159,170-200`). More threads may help some I/O-bound workloads and hurt others; the default-all-cores claim is not a benchmark (`README.md:109-115`).

**Risks/correctness traps:** Concurrent operations on paths in the same inode/group can race, and parallel group processing can change the representative or partial-failure behavior (`src/hld.rs:156-190`). Dry-run must remain non-mutating, and link ordering should be specified before adding parallelism.

**Measure (proposed):** On disposable copies with many duplicate small files, compare actual linking and `--dry-run` across `-j` values. Use `strace -c -f -e trace=link,linkat,unlink,utimensat,chmod` to distinguish syscall volume from hashing time (`src/hld.rs:183-190,204-209`).

### 8. Validate path-only cache entries with metadata when mutability is allowed

**What to change:** If cached files are not guaranteed immutable, extend or validate cache entries with `(dev, ino, len, mtime)` (and consider ctime) using metadata already collected in the find phase. Re-hash and update the entry on mismatch (`src/hld.rs:50-56,66-70,127-129`). If the README's immutability guarantee is intentional, retain and document that contract instead of presenting this as a speed optimization (`README.md:59-68`).

**Why it helps:** The cache is currently looked up only by `PathBuf`, with no metadata check (`src/hld.rs:66-70,127-129`). A changed file can therefore reuse a stale digest; validating metadata is necessary before skipping a hash safely. For genuinely immutable files, this change provides no speed gain.

**Risks/correctness traps:** mtime granularity, inode reuse, and metadata changing after validation can cause incorrect hits. Use multiple fields and revalidate before mutation; do not rely on path existence alone (`src/hld.rs:118,127-129,170-190`). Cache format migration and old entries need an explicit policy.

**Measure (proposed):** Warm a cache, then modify a cached file with the same path—first with a size change, then with a same-size content change, and finally with an mtime-only change. Verify that the digest is recomputed and deduplication remains correct; separately time stable-cache runs to confirm that validation overhead is understood (`src/hld.rs:66-70`).

### 9. Benchmark a speed-oriented release profile

**What to change:** Compare the current `opt-level = "z"` with `opt-level = "3"` in a separate build/profile, initially retaining LTO and the other settings (`Cargo.toml:43-48`). Do not change `strip` or `panic = "abort"` as a performance experiment (`Cargo.toml:44,48`).

**Why it helps:** `z` is size-oriented, while hashing, bincode, sorting, and path handling are CPU work (`Cargo.toml:43-48`, `src/hld.rs:21-26,79-89,100-108`). A speed-oriented profile may help those parts, but I/O-bound runs may show little difference.

**Risks/correctness traps:** Larger binaries and longer LTO builds are possible; no runtime improvement is guaranteed. Keep a reproducible comparison so a profile change is not confused with a cache or filesystem effect.

**Measure (proposed):** Build current and opt-level-3 binaries into separate target directories, then run the same cold/warm fixture with `/usr/bin/time` and `perf stat`. Record binary size and build time alongside runtime (`Cargo.toml:43-48`).

### 10. Remove avoidable clones and allocations

**What to change:** Consume cache entries with an owning parallel iterator instead of `collect::<Vec<_>>().par_iter().cloned()` (`src/hld.rs:113-118`). Restructure `live_cache.extend(new_digests.clone())` to avoid cloning the whole new-digest map where ownership permits (`src/hld.rs:134`). Flatten glob results with `res.into_iter().flatten().collect()` rather than `res.iter().flatten().cloned()` (`src/hld.rs:230-233`).

**Why it helps:** These operations copy every `PathBuf`/cache entry and create avoidable temporary collections (`src/hld.rs:113-118,134,230-233`). They are likely secondary to I/O and syscalls, but cheap to test.

**Risks/correctness traps:** Preserve sorted/deduplicated order and the deterministic choice of the first path in each duplicate group (`src/hld.rs:79-89,156-157,231-233`). Do not replace ordering with an unordered hash set without addressing that behavior.

**Measure (proposed):** Use many overlapping globs and a large cache, then compare `/usr/bin/time` and `perf stat` before/after. If allocation tooling is available, measure allocations separately; do not infer a win from code shape alone.

## Quick wins vs structural changes

**Quick wins / low-effort experiments:** skip cache setup for an empty cache-glob list (#1), remove the clones in #10, benchmark opt-level 3 (#9), and test an explicit digest buffer (#6). Metadata reuse (#2) is also a contained change but needs race handling.

**Structural changes:** exactly-once inode scheduling (#3), a scalable cache format/locking protocol (#4), parallel traversal within a root (#5), and safe parallel linking (#7) require more design and correctness tests. Cache metadata validation (#8) is primarily a correctness/contract decision, not a guaranteed speed win.

## What NOT to do / false optimizations

- **Do not claim or implement an unconditional cache double-hash fix.** Ordinary cache hits are already returned through `new_digests` and consulted before `file_digest` (`src/hld.rs:66-70,123-132,148`); the warm-cache test expects no second cached-file digest log (`tests/tests.rs:201-230`). Target the actual inode race/separate cache pass instead (`src/hld.rs:62-71,123-132`).
- **Do not hold the inode mutex while hashing.** The current code deliberately performs `file_digest` between lock operations (`src/hld.rs:62-71`); wrapping that call in the mutex would serialize the main parallel workload.
- **Do not replace BLAKE3 merely because it is in the hot path.** The README already describes BLAKE3 as fast with a very low collision chance (`README.md:27-29`); profile CPU versus I/O before changing the hash or adding another pass (`src/hld.rs:21-26`).
- **Do not treat `strip`, `panic = "abort"`, or LTO as standalone runtime optimizations.** They are release settings, not evidence of a hot-path win; `opt-level = "z"` is the setting most directly in need of a speed comparison (`Cargo.toml:43-48`).
- **Do not further parallelize `path.exists()` as the first cache fix.** It is already in a parallel iterator, but it still performs a metadata operation for every cached path; reducing the number of calls is the relevant opportunity (`src/hld.rs:113-119`).
- **Do not replace deterministic sorting/deduplication with an unordered set without a design.** Duplicate groups use `dup[0]` as the representative and then process the remaining paths (`src/hld.rs:79-89,156-157`), while glob results are sorted and deduplicated (`src/hld.rs:231-233`).

## Open questions / unknowns needing profiling

- What fraction of runtime is disk read versus BLAKE3 CPU, and what buffer size does the current `io::copy` path actually use? The code shows the calls but not their measured costs (`src/hld.rs:21-26`).
- How large is the persistent cache in real uses, and how much time is bincode deserialization, `path.exists()` pruning, or serialization? These phases are visible statically but unmeasured (`src/hld.rs:100-142`).
- Does the exclusive cache lock serialize concurrent `hld` processes in practice, and what concurrency/atomicity guarantees are required? The lock spans cache hashing and writing (`src/hld.rs:92-98,123-146`).
- Is the documented “cached files must not change” guarantee strict? If not, path-only cache hits are a correctness problem that must be resolved before relying on cache speed (`README.md:59-68`, `src/hld.rs:66-70,127-129`).
- How do file-size distribution, filesystem `d_type` support, storage type, and `-j` settings affect glob/metadata/hashing scaling? The code has serial metadata and per-glob traversal (`src/hld.rs:51-56,213-230`).
- Which strategy—hardlink, symlink, or reflink—has the highest link-phase syscall cost after attribute restoration? The strategy dispatch and restoration are visible at `src/hld.rs:183-209`, but no strategy benchmark was run.
