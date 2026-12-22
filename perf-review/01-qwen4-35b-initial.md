# hld Performance Review — gufo/qwen4-35b, 2026-12-20

Independent, evidence-based speed review of `hld` (Hard Link Deduplicator, glehmann/hld @ working tree, ~450 LOC in `src/`). Focus: runtime, hashing, I/O, parallelism, syscalls, globbing, cache. Secondary notes on correctness only where they affect speed.

**Ground rules I followed:** no source files were modified; all measurements below were run by me on the review machine (32-core Linux box, rustc/cargo 1.100.1, release build via `cargo build --release`, which succeeded — only a `redundant_homepage` cargo warning). Fixtures were scratch data under `perf-review/.bench/` and were deleted afterward. Timings used `/usr/bin/time` with 2–3 repeats (no `hyperfine` available); at 10–40 ms scale, noise is ±5 ms, so treat sub-10 ms deltas as unreliable.

---

## Hot path / where time actually goes (with evidence)

The pipeline is: glob (`glob_to_files`, `src/hld.rs:212-235`) → stat all files (`src/hld.rs:50-56`) → hash everything in parallel (`src/hld.rs:59-77`) → serial relink loop (`src/hld.rs:156-159`) → optional cache write (`src/hld.rs:138-142`). Where time goes depends entirely on **file size × count** and **page-cache state**:

**Measured (this machine, page-cache-warm, NVMe-class box):**

| Experiment | Workload | Result |
|---|---|---|
| A | 400 files × 1 MiB (400 MiB), cold hash, default 32 threads, dry-run | real 0.01 s, user 0.12–0.14 s, sys 0.05–0.09 s (3 repeats) |
| B | 4000 files × 64 KiB (256 MiB), 32 threads | real 0.01–0.02 s |
| C | same as B, `-j1` | real 0.11 s → **~6–10× speedup from rayon** on file count |
| D | same as B, `-j4` | real 0.03 s |
| G→H | 656 MiB hashed cold vs warm 2000-entry cache | real 0.04 s → 0.01 s (⚠️ partly confounded: earlier non-dry-run had already hardlinked some fixture files, so inode-map hits contributed; see caveat below) |
| I vs J | 2000 × 64 KiB files, **all digests from cache** (I) vs **all re-hashed** (J), clean fixtures, no dedup side effects | I: 0.01–0.02 s; J: 0.02 s — **cache hit saved almost nothing at this scale** |
| strace (B) | 4000-file dry run | **14 014 `statx`, 4 016 `openat`, 4 013 `close`, 36 018 `read`, 247 `getdents64`**; `read` = 54.8 % of strace-inflated time |
| strace (I) | 2000-file cache-hit run | **14 021 `statx`**, ~0 `read`, 6 `getdents64` — syscall-bound |

**Conclusions from measurements:**

1. **On warm page cache with big files, hashing is nearly free here** (400 MiB in ~10 ms wall across 32 threads ⇒ blake3 + rayon is doing its job; ~2 GB/s/core single-threaded implied by experiment C). The README's "0.47 s for 896 MB" (README.md:9-15) is a 2017 laptop number; on this box the same shape of workload is an order of magnitude faster. Any optimization must be validated on *cold* storage or network FS, which I could not test (no root to drop caches — flagged as unknown, see Open questions).
2. **Syscalls, not hashing, dominate small-file workloads.** ~3.5 `statx` per file in the normal dedup flow (glob's `symlink_metadata` at `src/hld.rs:219-225`, the `path_inos` stat loop at `src/hld.rs:52`, and re-stats inside `file_hardlinks` at `src/hld.rs:171,174,182`). On a cache hit the run does **zero reads yet still issues ~7 stats/file** (my synthetic fixture double-listed files, inflating it; even the plain 4000-file run shows 14 014 stats for 4000 files).
3. **`io::copy` uses an 8 KiB buffer.** 36 018 reads / 4000 files = 9.005 reads per 64 KiB file = exactly 8 × 8 KiB fills + 1 EOF probe (`src/hld.rs:25`). That is 8× more `read` syscalls (and 8× more buffer copies) than a 64–256 KiB buffer or mmap would need.
4. **Every nonempty file is hashed, even when its size can never match any other file.** The size is already in hand at `src/hld.rs:50-56` but is only used as a `> 0` filter (`src/hld.rs:53`); hashing at `src/hld.rs:59-77` ignores it. For corpora with diverse file sizes this hashes a large fraction of bytes that provably cannot duplicate anything.
5. **The cache barely pays for small files.** Experiment I vs J: with 2000 × 64 KiB files, cache hits saved ~0 ms because glob + stat + bincode load + `path.exists()` pruning (`src/hld.rs:114-119`) cost about as much as blake3 itself on warm cache. The cache is a win for large files or slow disks (not verifiable here), and roughly neutral-to-slightly-positive otherwise. Also note G/H caveat: the clean I/J pair is the trustworthy cache measurement.
6. **Directory-walk parallelism is per-glob-pattern, not per-directory.** `glob_to_files` parallelizes over patterns (`src/hld.rs:213-214`), but `-r` collapses to exactly one pattern per root (`src/main.rs:32-40`), so a recursive run walks the whole tree with one thread doing `getdents64`/`statx`. My 2000-files-in-500-dirs fixture showed no measurable walk cost on this box (0.00–0.01 s), so I flag this as a **structural risk on huge trees / slow storage, not a measured bottleneck here**.

**Not a bottleneck (measured reasoning):** the `Mutex<HashMap>` `ino_map` (`src/hld.rs:46`) — critical sections are two HashMap ops on a 16-byte key, nanoseconds; with 32 threads over ≥64 KiB files contention cannot plausibly matter. I did not observe it and would not optimize it blind (see "What NOT to do").

---

## Ranked suggestions

| # | Suggestion | Evidence (file:line) | Expected impact | Effort | Risk |
|---|---|---|---|---|---|
| 1 | **Size pre-bucketing**: hash only files whose size occurs ≥2× (after cache/ino short-circuits) | sizes collected but unused for filtering, `src/hld.rs:50-56`, hashed unconditionally `src/hld.rs:59-77` | **High** on diverse-size corpora: can skip 50–90 % of bytes hashed (guess — must measure on a real corpus); zero harm otherwise | S | Low (size is a sound necessary condition for duplicates) |
| 2 | **Cut redundant `statx`**: carry `(dev, ino, len)` from the stat loop into `file_hardlinks`; drop re-stats | stats at `src/hld.rs:52`; re-stats at `src/hld.rs:171,174,182`; measured 3.5 statx/file | Medium on cold dentries/NFS; small locally (sys was 0.05–0.11 s per run) | S–M | Low; staleness window already assumed by design |
| 3 | **Bigger read buffer or mmap for hashing** (blake3 `mmap` feature or manual 256 KiB–1 MiB loop instead of `io::copy`) | `io::copy` 8 KiB buffer implied by 9 reads/64 KiB file, `src/hld.rs:25`; blake3 lacks `mmap` feature, `Cargo.toml:31` | Medium: 8–128× fewer `read` syscalls & copies; biggest on large files | S | Low–Medium: mmap page-fault overhead on tiny files; keep size threshold |
| 4 | **Parallelize dedup application** (`file_hardlinks` loop is serial) | serial loop `src/hld.rs:156-159`; 5–6 syscalls per group `src/hld.rs:171-190` | Medium on many duplicate groups / slow FS; groups are independent | S | Low |
| 5 | **Cache key: add `(size, mtime, dev, ino)` validation** instead of path-only | `HashMap<PathBuf, Hash>` `src/hld.rs:92-149`; no invalidation anywhere | Correctness-driven speed win: makes caches safe on mutable dirs, avoiding full rehash workarounds; also enables mtime-based skipping | M | Medium: mtime granularity/`utimensat` traps; must document |
| 6 | **Move cache-file hashing outside the exclusive flock** | lock at `src/hld.rs:98`, hashing under lock `src/hld.rs:124-133`, unlock `src/hld.rs:146` | Concurrency win: parallel `hld` invocations no longer serialize on cache-glob hashing | S–M | Medium: TOCTOU — revalidate cache state under lock before writing |
| 7 | **`opt-level="z"` likely hurts throughput** — A/B against `"2"`/`"3"` | `Cargo.toml:45` (`opt-level = "z"`, with `lto`, `codegen-units=1` at 46-47) | Unknown, plausibly low single-digit % on copy/sort loops; blake3 itself is runtime-SIMD so unaffected | XS | Low (binary size grows; README prizes small binaries — tradeoff) |
| 8 | **Parallel directory walk within one glob pattern** (e.g. rayon over top-level subtrees, or `walkdir`+rayon) | `par_iter` over patterns only `src/hld.rs:213-214`; `-r` = one pattern `src/main.rs:32-40` | Potentially large on huge trees/cold dentries (unverified here); ~0 on small inputs | M | Medium: error aggregation, ordering (sort already exists at `src/hld.rs:232`) |
| 9 | **Bound the cache**: prune entries not merely for existence but relevance; avoid full-map clone per run | existence-only pruning `src/hld.rs:114-119`; `live_cache.extend(new_digests.clone())` `src/hld.rs:135`; monotonic growth (no eviction) | Matters only for 100k+ entry caches: deserialization + stats + clone | S | Low |
| 10 | **Trim `glob_to_files` allocations**: dedup-by-reference before cloning `PathBuf`s | per-glob `VecDeque` + `flatten().cloned()` `src/hld.rs:222-231` | Tiny–small at millions of files (allocator pressure) | XS | Low |

---

## Expanded suggestions

### 1. Size pre-bucketing — skip hashing files that cannot be duplicates

**What to change.** In `find_file_duplicates` (`src/hld.rs:43-89`), after building `path_inos` (`src/hld.rs:50-56`), group entries by `metadata.len()`. Any size class of size 1 can never have a duplicate (hardlinks/symlinks/reflinks preserve content ⇒ size), so those files can be dropped from the hashing set entirely (or kept only for the final "no duplicates" accounting). Files whose size class is ≥2 still hash, but the ino_map and cache short-circuits (`src/hld.rs:62-70`) still apply first.

**Why it helps.** Today every nonempty file is hashed (`src/hld.rs:53` only filters zero-length). Real corpora (build dirs, downloads, media) have many size-unique files. Hashing is the dominant cost for big-file workloads (experiment A: 400 MiB ⇒ ~10 ms here, but the same bytes at 2 GB/s/core is exactly the budget a user's slow disk eats). Skipping provably-unique sizes converts hashing work into one HashMap pass.

**Risks / correctness traps.**
- Hardlink candidates always share size — the filter is sound. Do **not** be tempted to extend it to partial-file or leading-bytes hashing without a fallback.
- Cache interaction: a cached file whose size changed since caching would be dropped by size but is also wrong in cache anyway — see suggestion 5; keep behavior consistent.
- The saved-bytes report (`src/hld.rs:154-166`) is unaffected, but `trace!`/`debug!` output will change; tests that assert on digesting behavior for unique-size files could notice (I did not run the test suite; see Build/test note).

**How to measure.** Build a fixture with 1000 random-sized files (e.g. `seq`-driven `dd` from 1 KiB to 1 MiB) plus 100 duplicated pairs; time `hld -n -C cache "fix/**/*.bin"` before/after. Expect near-proportional reduction in `user` time. Complements: `strace -c -f` to confirm `read`/`openat` counts drop.

### 2. Eliminate redundant `statx` syscalls

**What to change.** Three redundant stat rounds exist:
1. `path_inos` stats every file (`src/hld.rs:52`).
2. `file_hardlinks` re-stats the group root (`src/hld.rs:171`), every hardlink candidate (`src/hld.rs:174` via `inos`), and the destination again (`src/hld.rs:182`).

Thread `(dev, ino, len)` (already computed at `src/hld.rs:54`) through the digest/result pipeline so `file_hardlinks` can compare inodes without syscalls. The `dest_metadata` at `src/hld.rs:182` is genuinely needed (it describes the file about to be replaced), so keep that one.

**Why it helps.** Measured: 14 014 `statx` for a 4000-file run (strace above) ≈ 3.5 per file; on a cache-hit run stats were the *only* significant syscall class. On warm local FS this saves tens of ms; on NFS/cold-dentry/network FS each `statx` can cost 0.1–10 ms, so this is the difference between seconds and minutes at scale.

**Risks / correctness traps.**
- TOCTOU: if a file is replaced between the stat phase and the link phase, stale `(dev, ino)` could cause a wrong "already linked" decision. The tool already has this race (it stats, then removes and links); carrying metadata forward widens the window slightly. Mitigation: keep the fresh `dest_metadata` stat at `src/hld.rs:182`, and document that `hld` is not safe against concurrent mutation.
- The `hinode != inode && hinode.0 == inode.0` check (`src/hld.rs:175`) compares *different* inodes on the *same device* — make sure the carried tuple preserves `(dev, ino)` exactly, including for cache paths that also flow through `chain(caches, paths)` (`src/hld.rs:51`).

**How to measure.** `strace -c -f ./target/release/hld -n ...` before/after: target ≤2 `statx` per file. Wall-clock delta will be small locally; use a FUSE/NFS mount or `vmtouch -e`-style eviction if available to amplify.

### 3. Hash with a large buffer or mmap instead of `io::copy`'s 8 KiB

**What to change.** `file_digest` (`src/hld.rs:21-27`) uses `io::copy(&mut file, &mut hasher)`. Since `blake3::Hasher` implements `Write` (not `WriteV2`), std's `io::copy` falls back to an 8 KiB stack buffer — confirmed empirically: exactly 9 `read` syscalls per 64 KiB file (36 018 reads / 4000 files). Options, in increasing ambition:
- (a) Manual loop reading into a reusable 256 KiB–1 MiB `[u8]` buffer and feeding `hasher.update` (or `write_all`), or
- (b) enable blake3's `mmap` feature (`Cargo.toml:31` currently `features = ["serde"]`) and use `blake3::read::read_hasher_mmap` for files above a threshold (e.g. ≥1 MiB), keeping the buffered loop below it.

**Why it helps.** 8–128× fewer `read` syscalls and one fewer copy per chunk. On warm cache the win is modest (experiment A showed hashing already fast), but on cold storage or when CPU/sys time matters (millions of files), fewer syscalls directly cuts `sys` time — measured `sys` was 30–60 % of CPU time in small-file runs.

**Risks / correctness traps.**
- mmap on many small files is *worse* (page-fault + VMA overhead per file); gate on file size.
- mmap of a file being concurrently truncated can SIGBUS; the tool already assumes quiescent input, but note it.
- Verify the blake3 `mmap` feature actually exists in 1.8.5 in the lockfile before committing to (b) — I did not verify the feature list, only that it is absent today. Fallback (a) has no such dependency question.

**How to measure.** `strace -c -f` read counts (target: ~1 read per ≥256 KiB); `perf stat` on a large-file fixture for `sys` ms and cycles. A/B on 400 MiB × 1 MiB fixture (experiment A shape).

### 4. Parallelize the relink phase

**What to change.** `hardlink_deduplicate` loops serially over duplicate groups (`src/hld.rs:156-159`). Groups are disjoint (each path appears in exactly one group — the merge at `src/hld.rs:79-83` partitions paths), so `par_iter` over `dups` is safe. Accumulate `dedup_size`/`dedup_files` atomically or via rayon reduction.

**Why it helps.** Each group costs ≥2 stats + unlink + link + `utimensat` + `chmod` (`src/hld.rs:171-190,203-209`) — 6+ serial syscalls per group. A 2000-group run pays ~12k syscalls on the critical path after hashing finishes. On slow FS this phase can rival hashing time.

**Risks / correctness traps.**
- Log output interleaving (`debug!` inside `file_hardlinks`, `src/hld.rs:176-181`) — cosmetic only.
- Failure semantics: today the first error aborts the whole loop mid-way; rayon will too, but with less deterministic partial state. Decide and document.
- Do not parallelize *within* a group (root must exist before links are made to it — actually order within a group doesn't matter for hardlinks, but keep it simple).

**How to measure.** Fixture with many duplicate groups (e.g. 5000 × 4 KiB files in 1000 groups), `hld` non-dry-run on a copy, `perf stat` sys time; compare serial vs parallel wall time.

### 5. Cache entries keyed by content identity: `(path → (size, mtime_nsec, dev, ino, digest))`

**What to change.** Replace `HashMap<PathBuf, Hash>` (`src/hld.rs:92-149`, `src/hld.rs:47,66`) with a value struct carrying validating metadata. On lookup, stat the file (one stat — you already do it in `path_inos`, `src/hld.rs:52`) and trust the cached digest only if `(size, mtime, dev, ino)` match.

**Why it helps (speed angle on a correctness issue).** Today a cached file that changed silently yields a stale digest (`src/hld.rs:66` returns it without hashing) — two files with *different* content can be declared duplicates and hardlinked, which destroys data. The README fences this off ("guarenteed to *not* change", README.md:47-49), but in practice users point `-c` at build dirs that *do* change, and the safe workaround is `--clear-cache` + full rehash. Validating metadata makes the cache safe on mutable inputs, which is itself a speed feature: no more cache-clearing rehashes. Bonus: entries whose files vanished are already pruned (`src/hld.rs:118`); add relevance bounding per suggestion 9.

**Risks / correctness traps.**
- mtime granularity and `utimensat`-tampered mtimes can produce false hits — combine size+mtime+ino, and document residual risk. `dev+ino` catches replace-in-place.
- Format change breaks existing cache files — bump a version field; `bincode::deserialize_from(...).unwrap_or_default()` (`src/hld.rs:107`) already degrades to empty on mismatch, so this fails safe (but silently — consider a `debug!`).
- Cache-file format migration cost: first run after upgrade rehashes everything once.

**How to measure.** Functional bench: cache a file, mutate it in place (`dd conv=notrunc`), rerun; before = wrong dedup, after = rehash + correct. Perf: unchanged for hit-heavy workloads (one extra tuple compare); verify with experiment-I-style fixture.

### 6. Don't hash under the global cache flock

**What to change.** `update_cache` takes an exclusive `flock` (`src/hld.rs:96-98`) and then hashes *all* cache-glob files that miss the cache (`src/hld.rs:124-133`) while holding it, unlocking only at `src/hld.rs:146`. Restructure: (1) lock, load, prune, snapshot which paths need hashing, unlock; (2) hash in parallel; (3) re-lock, re-check (another process may have populated entries), merge, write, unlock.

**Why it helps.** Two concurrent `hld` runs (parallel CI jobs deduplicating the same `~/.m2` cache) fully serialize today: the second blocks for the entire first run's hashing phase. Moving hashing out of the critical section restores cross-process parallelism. Single-process wall time is unchanged.

**Risks / correctness traps.**
- TOCTOU between snapshot and re-lock: another process may have hashed a file that changed in between; with suggestion 5's validating keys this becomes manageable, without it it's no worse than today.
- Lock file lifecycle: note `File::create(&lock_path)` runs even in dry-run (observed: `cache.lock` created during `-n` runs) — harmless but tidier to skip.
- Keep the "updated" change-detection logic (`src/hld.rs:112-113,136`) intact or dry-run semantics drift.

**How to measure.** Launch two `hld` instances concurrently against the same cache path with a large `-c` set; today the second's wall time ≈ sum of both; after, they should overlap. `flock` visibility via `strace -f -e trace=flock`.

### 7. Reconsider `opt-level = "z"` for a throughput tool

**What to change.** `Cargo.toml:43-48` sets `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`. LTO + 1 CGU are fine; `"z"` optimizes for size at a typical cost to loops (the `io::copy` glue, sort, HashMap probing). A/B `"z"` vs `"2"`/`"3"`.

**Why it helps.** Unknown magnitude — honestly a guess until measured. blake3's SIMD kernels are unaffected (runtime dispatch, prebuilt), so expect low single-digit percent on the copy/sort/syscall-glue portions, possibly nothing. But it's a one-line, zero-risk experiment.

**Risks / correctness traps.** Binary size grows (README's release story prizes small UPX-able binaries, README.md:135-141). Reasonable compromise: keep `"z"` for the packaged release, benchmark with `"3"`, and only adopt if the delta is real on a cold-storage fixture.

**How to measure.** `RUSTFLAGS`-free A/B: build both profiles, run experiment-A fixture 10× each, compare `user`+`sys` medians. Need a bigger fixture than mine to see through noise (e.g. 2–4 GiB).

### 8. Parallelize the directory walk inside a single pattern

**What to change.** `glob_to_files` parallelizes over glob *patterns* (`src/hld.rs:213-214`), and `-r` produces exactly one `{d}/**/*` pattern per root (`src/main.rs:32-40`). For a recursive run over a deep tree, `getdents64`+`statx` traversal is single-threaded. Options: split the pattern at the root's immediate children and recurse per child via rayon; or swap `glob` for `walkdir`/`jwalk` driven by rayon.

**Why it helps.** On huge trees with cold dentries or network FS, serial traversal of millions of entries is plausibly the whole runtime. **I could not demonstrate this on my box** (2000 files / 500 dirs walked in <10 ms); this is code-structural evidence plus strace showing 247 `getdents64` concentrated in few threads, not a measured bottleneck. Validate on a multi-100k-entry tree before investing.

**Risks / correctness traps.**
- Output order: currently sorted+deduped (`src/hld.rs:232-233`) so parallelism is safe for determinism — keep the sort.
- Error aggregation: `glob` yields per-entry `Result`s (`src/hld.rs:218`); a parallel walker must preserve the "one bad entry fails the run" semantics or intentionally change them.
- Symlink handling must stay `symlink_metadata`-based (no follow) to match today's file-only filter (`src/hld.rs:219-225`).

**How to measure.** Generate 200k-file tree (`mkdir -p` loops + hardlink farm), cold-drop dentries if possible (`find ... -exec touch`), time `-r` runs; expect the walk phase (isolate with `perf record`/`--filter`) to parallelize.

### 9. Bound cache size and stop cloning the whole map

**What to change.** (a) `live_cache.extend(new_digests.clone())` (`src/hld.rs:135`) clones the full map every run; restructure so `new_digests` is consumed or built from references. (b) Prune by relevance, not just existence (`src/hld.rs:118`): entries for paths outside any current glob live forever, so the cache grows monotonically and every run pays deserialize + `statx`-per-entry + serialize cost.

**Why it helps.** Only matters at 100k+ entries (my 2000-entry cache was 150 KB and load was invisible), but the growth is unbounded by design; a user caching `~/.m2` across years will hit it. Per-entry cost today: 1 `PathBuf` alloc on deserialize, 1 `exists()` stat, 1 clone, 1 serialize — all O(cache size) per run.

**Risks / correctness traps.** Aggressive relevance pruning could evict entries a *different* invocation (different globs, same `-C` path) needs; prefer TTL or size-cap eviction over glob-relevance. bincode has no cheap partial-update; full rewrite per change is inherent unless the format changes.

**How to measure.** Generate 200k cache entries synthetically (script writing through a tiny bincode emitter, or repeated `-c` runs over growing trees); time run N vs N/10.

### 10. Minor: allocation trim in `glob_to_files`

**What to change.** Each glob builds a `VecDeque<PathBuf>` (`src/hld.rs:216-229`), then *everything is cloned* into the final vec (`src/hld.rs:231`), sorted, deduped. Dedup on `&PathBuf` (or sort a `Vec<&PathBuf>`), then clone survivors once. Saves N `PathBuf`/`String` allocations per run at millions of files. Tiny win; do it opportunistically, not as a project.

---

## Quick wins vs structural changes

**Quick wins (≤ a day, low risk):**
- #1 size pre-bucketing (biggest expected win/effort ratio; ~20 lines in `find_file_duplicates`)
- #3(a) manual large-buffer read loop in `file_digest` (a few lines)
- #4 parallel relink loop (`par_iter` + reduction)
- #10 dedup-before-clone in `glob_to_files`
- #7 profile A/B (`opt-level`) — zero code, pure measurement

**Structural (need design care):**
- #5 cache key with validating metadata (format migration + safety semantics)
- #6 lock restructure (TOCTOU reasoning)
- #8 parallel directory walker (new traversal dependency, error semantics)
- #9 cache lifecycle/eviction policy

---

## What NOT to do / false optimizations

1. **Don't replace blake3 with a "faster" hash** (xxhash, etc.). blake3 already runs at multiple GB/s/core with SIMD dispatch; collisions here mean silent data corruption via wrong hardlinks. No measurable win, severe risk.
2. **Don't `RUSTFLAGS=target-cpu=native` for blake3.** It does runtime SIMD dispatch; you'd only affect the trivial glue code, at the cost of portability.
3. **Don't optimize the `Mutex<HashMap>` `ino_map` (`src/hld.rs:46`) without a profile.** Critical sections are two map ops on 16-byte keys. If #1 lands, far fewer files reach it anyway. A `DashMap`/sharded map would add complexity for unmeasured gain.
4. **Don't add async/io_uring.** Rayon threads already overlap blocking reads; at observed scales (tens of ms) the coordination cost would dominate. Revisit only if profiling on cold storage shows thread-starved I/O.
5. **Don't trust the README's 0.47 s benchmark as a regression baseline** (README.md:7-15) — it's a 2017 laptop on unknown storage. Establish per-machine baselines with the fixtures above.
6. **Don't pre-sort or pre-hash cache files "to help"** — `update_cache` already avoids double hashing within a run: `new_digests` includes cache *hits* (`src/hld.rs:125-133`) and is what `find_file_duplicates` consults (`src/hld.rs:47,66`). I verified this path; there is no double-hash bug to fix (contrary to the hint I was given to check).
7. **Don't parallelize `update_cache`'s digest loop further** — it's already `par_iter` (`src/hld.rs:125`); the problem there is the lock scope (#6), not thread count.

---

## Open questions / unknowns needing profiling

1. **Cold-storage behavior is untested.** I had no root to drop page caches (`echo 3 > /proc/sys/vm/drop_caches`) and no second machine. All "hashing is cheap" conclusions hold only for warm cache. This is the single biggest gap: on spinning disk / busy NAS, #1 and #3 dominate everything else.
2. **Network filesystems (NFS/SMB/FUSE).** Per-`statx` latency (0.1–10 ms) would make #2 (redundant stats) and #8 (serial walk) the top priorities. Unverified here.
3. **Large caches (≥100k entries).** Deserialize + `exists()`-pruning + full-rewrite costs (#9) are extrapolated, not measured; my largest cache was 2000 entries / 150 KB.
4. **Rayon spin-wait under blocking I/O.** rayon workers spin before sleeping; with disk-bound hashing this can burn CPU and slow the I/O path. Needs `perf top`/`pidstat` on a cold-storage run to confirm or dismiss.
5. **Huge flat directories** (≥100k entries in one dir): glob's serial `getdents64` + per-entry `symlink_metadata` may dominate; not tested.
6. **`--parallel` semantics.** `-j` rebuilds the global pool (`src/main.rs:26-30`); whether user-selected thread counts interact well with the serial phases (stat loop `src/hld.rs:51-56`, relink loop `src/hld.rs:156-159`) is unmeasured — those phases ignore `-j` entirely today, which is itself worth documenting.
7. **Test-suite runtime impact of any change**: I did not run `cargo test` (instruction was not to change code to test); `tests/tests.rs` uses `lipsum`-generated small files, so it will not catch perf regressions — a criterion bench (e.g. `cargo bench` with criteria.rs, or the fixtures above scripted into CI) does not exist today.

---

*Build note: `cargo build --release` completed successfully (incremental; only a `redundant_homepage` lint warning). All timings from `/usr/bin/time -f` with 2–3 repeats; fixtures deleted after use; no repository files other than this report were created or modified.*