# Performance review — hld (Hard Link Deduplicator)
**Reviewer model:** `strata/qwen3.8-flash-next` · **Date:** 2026-12-20 · **Independent initial pass**

Scope reviewed: `src/hld.rs` (244 lines), `src/main.rs` (55), `src/cli.rs` (88), `src/strategy.rs`, `src/error.rs`, `Cargo.toml`, `README.md`, `tests/tests.rs`, `tests/tests_cli.rs`. Repo at `94a6ec6`, branch `master`.

This review deliberately focuses on speed: runtime, hashing, I/O, parallelism, cache, globbing, metadata syscalls.

---

## 0. What I actually measured (so the claims below are not vibes)

I did **not** modify any source. All commands below were run against the existing `target/release/hld` (built from HEAD with the committed profile, 933,536 bytes). Fixtures were created outside the repo, in the session workspace.

**Machine:** AMD Ryzen AI MAX+ 395, 32 CPUs, AVX2 **and** AVX-512 available (`/proc/cpuinfo`), 60 GB RAM (54 GB already used at measurement time — the machine was not idle), ext4 on NVMe mounted `rw,relatime`.

**Fixtures**

| name | contents | on-disk size |
|---|---|---|
| `unique/` | 2,000 files × 512 KiB, all content distinct (no duplicates) | 1.00 GB |
| `dups/` | 1,000 files × 512 KiB, 500 identical pairs | 501 MB |
| `tiny/` | 20,000 files × 1 KiB in 200 dirs, all distinct | 79 MB |
| `mixed/` | 5,000 files, random 1 KiB–1 MiB sizes, all content distinct (so essentially every size is unique) | 2.5 GB |
| `cdir/` | 500 × 512 KiB, distinct, disjoint from the others | 251 MB |

**Toolchain baseline:** `cargo build --release` → already up to date (`Finished ... in 0.08s`). `cargo test` → **22 tests pass** (1 unit + 12 `tests/tests.rs` + 9 `tests/tests_cli.rs`), 0 failures. Nothing else was changed.

**Wall time (release build, warm page cache unless stated)**

| workload | j1 | j4 | j8 | j32 (default) |
|---|---|---|---|---|
| 1 GB `unique`, `-n` dry run | 0.28–0.38 s | 0.10 s | 0.05 s | 0.02–0.04 s |
| 1 GB `unique`, **cold** (`posix_fadvise(DONTNEED)` before run) | 0.28 s | – | – | 0.16 s |
| 2.5 GB `mixed`, `-n` dry run, warm | – | – | – | 0.05 s (0.75 s user + 0.50 s sys CPU) |
| 2.5 GB `mixed`, cold | – | – | – | 0.39 s |
| 20,000 × 1 KiB `tiny` | 0.11–0.13 s | 0.10 s | 0.09 s | 0.07–0.10 s |
| 20,000 × 1 KiB `tiny`, **sys CPU time** | 0.06–0.08 s | 0.12 s | 0.13 s | **0.38–0.51 s** |

**Syscall counts (`strace -f -c`; counts are trustworthy, the "seconds" column is inflated by strace and is *not* used for any claim)**

| run | statx | read | openat | close | other |
|---|---|---|---|---|---|
| 1 GB `unique`, j1 | 4,004 | **130,008** | 2,009 | 2,008 | – |
| 20k `tiny`, j1 | 40,204 | 40,007 | 20,208 | 20,207 | getdents64 402 |
| real dedup run on 500 pairs (j32, `-l debug`) | **3,512** | 65,019 | 1,019 | 1,016 | unlink 500, linkat 500, **chmod 500, utimensat 500**, write 1,503 (debug logs) |
| 20k `tiny` with `-c tiny tiny` | **140,913** | – | – | – | – |
| 20k `tiny` with no `-c` | 40,210 | – | – | – | – |
| 500-file run against a 20,500-entry cache | **23,513** | – | – | – | – |

**Digest counts** (counted as `grep -c "computing digest"` from `-l debug` output, i.e. real full-file hash operations):

| run | digests computed |
|---|---|
| 1 GB `unique` (no duplicates at all) | 2,000 / 2,000 files |
| 2.5 GB `mixed` (no duplicates, all sizes unique) | 5,000 / 5,000 files |
| already-linked 500-pair tree, `-j1` | **500** (perfect inode dedup) |
| same tree, `-j8` / `-j32`, repeated | 690, 693 / 584, 658, 684 (**17–39 % redundant hashing**) |
| `-c cdir unique`, run 1 | 2,500 |
| `-c cdir unique`, run 2 | **2,000** (only the 500 `-c` files were reused) |
| `-c unique unique`, run 1 → run 2 | 2,000 → **0** |

**A verified syscall model of the current code.** All four statx totals above are reproduced exactly by:

- 1 `statx` per globbed entry — `src/hld.rs:219-224` (`symlink_metadata()` in `glob_to_files`);
- 1 `statx` per candidate — `src/hld.rs:52` (`fs::metadata` in `find_file_duplicates`);
- 1 `statx` per **cache entry, every run** — `src/hld.rs:118` (`path.exists()` in the pruning filter);
- 3 `statx` per duplicate group member — `src/hld.rs:171`, `src/hld.rs:174`, `src/hld.rs:182` (and `:174`/`:182` are `fs::metadata(hardlink)` on the *same path*, i.e. literally the same syscall twice);

and `read` counts by `ceil(size / 8 KiB) + 1` — `src/hld.rs:25` (`io::copy`), which uses std's 8 KiB stack buffer: 65 reads per 512 KiB file, 2 per 1 KiB file.

Cache file size: 1,207,008 bytes for 20,500 entries = **58.4 B/entry** (blake3 `Hash` is `struct Hash([u8; 32])` with derived serde — vendored `blake3-1.8.7/src/lib.rs:238-240` — so 32 B of digest + the path).

---

## 1. Hot path — where time actually goes

The pipeline is: `main.rs:42-43` glob → `main.rs:46` → `hld.rs:153` `find_file_duplicates` → `hld.rs:156-159` link loop.

1. **Reading bytes is the single biggest cost when data is cold.** Cold 1 GB at j32 = 0.16 s vs warm 0.02 s (8×). Cold 2.5 GB = 0.39 s vs warm 0.05 s. `hld.rs:25` reads every non-empty candidate in full, and — measured — **every** candidate is read: 2,000/2,000 for `unique`, 5,000/5,000 for `mixed`. Nothing in `find_file_duplicates` (`hld.rs:49-76`) uses the file size it just obtained at `hld.rs:52` except the `len() > 0` test at `hld.rs:53`. So hld pays a full read + full BLAKE3 of the entire tree before it knows whether *any* duplicate exists.

2. **BLAKE3 is not the bottleneck on this machine — reading and syscalls are.** Measured warm single-thread hashing of 1 GB ≈ 0.20–0.26 s user time (≈4–5 GB/s/core, AVX-512), and j32 finishes 1 GB in 0.02 s. On a 2017-era AVX2/SSE laptop (the README's reference machine, `README.md:15`) hashing would be several times more expensive, but the *bytes read* argument is hardware-independent: skipping a file's bytes skips both I/O and hash time.

3. **Metadata syscalls dominate many-small-files workloads.** For 20k × 1 KiB files: 40,204 `statx` + 40,007 `read` + 20,208 `openat` + 20,207 `close` = ~120k syscalls, i.e. ~6 syscalls per file, of which **three are avoidable** (see §2.3, §2.5). Wall time 0.11 s at j1, and it stops improving past ~8 threads (j8 0.09 s → j32 0.07–0.10 s) while **kernel CPU time explodes 0.06 s → 0.47 s**. That is contention, not throughput.

4. **The `Mutex<HashMap>` at `hld.rs:46` is both a contention point and a race.** Each parallel task takes the lock at `hld.rs:62` and again at `hld.rs:71`. Because it is populated lazily by racing threads, hardlinked pairs are frequently hashed twice — measured 500 digests at `-j1` versus 584–693 at `-j8`/`-j32` on the same already-linked tree.

5. **The cache is expensive to maintain and mostly useless for `files`.** `update_cache` (`hld.rs:92`) deserializes the whole cache, re-allocates it (`hld.rs:115-119`, `collect::<Vec<_>>()` + `.cloned()`), `statx`-checks every entry (`hld.rs:118`), then **returns only `new_digests`** (`hld.rs:148`), which contains digests for the `-c` paths only (`main.rs:46` → `hld.rs:47`). Measured: a 500-file run against a 20,500-entry cache performed 23,513 `statx`; a 20k-file run spent 0.17–0.18 s with the cache vs 0.07–0.08 s without it (**+140 % for zero benefit**, because the cached digests were reused but the machinery cost more than the hashing it saved); and a run whose `files` were never passed via `-c` rehashed **2,000/2,000 files on the second run**.

6. **Linking is cheap and is *not* worth optimizing.** Fresh 501 MB tree, dry run 0.05 s vs real run 0.04 s; the real run added 500 `unlink` + 500 `linkat` + 500 `chmod` + 500 `utimensat` and the total did not increase measurably.

7. **The overlap of `-c` and `FILE` silently multiplies the work.** `hld.rs:51` chains `caches` and `paths` into the candidate list, so a path passed both ways appears twice, becomes a 2-member "duplicate group" against itself, and triggers the whole `file_hardlinks` path for it. Measured: `hld -c tiny tiny` = **140,913 statx** vs **40,210** without `-c` (3.5×), and it reports `20.48 MB saved in the deduplication of 20000 files` while linking nothing (`hld.rs:201` reports `metadata.len() * hardlinks.len()` regardless of whether a link was created — the `else` branch at `hld.rs:192-199` is counted as saved too). A second run on an already-linked tree again reported `262.14 MB saved in the deduplication of 500 files`.

---

## 2. Ranked suggestions

| # | Suggestion | Evidence (file:line) | Expected impact | Effort | Risk |
|---|---|---|---|---|---|
| 1 | **Two-stage candidate filter: bucket by `(dev, size)` first, then hash a bounded prefix, full-hash only buckets with ≥2 members** | `hld.rs:49-76`; only `len() > 0` is used at `hld.rs:53`; measured 2,000/2,000 and 5,000/5,000 files fully hashed on duplicate-free corpora; cold 2.5 GB = 0.39 s vs 0.05 s metadata-only | Large on first/cold runs: bounded by the measured 0.39 → ~0.05 s (≈8×) for a corpus where no size repeats; proportional to the fraction of non-duplicate bytes otherwise | M | Low if the prefix stage is strictly a *pre-filter* and never a substitute for the final digest |
| 2 | **Key the digest cache by `(dev, ino, size, mtime)` and return the whole live cache, not just `new_digests`, so `files` benefit too** | `hld.rs:92`, `hld.rs:124-132`, `hld.rs:148`, consumed at `hld.rs:47` and `hld.rs:66`; measured run 2 rehashes 2,000/2,000 `files`, while `-c`-covered paths get 0 digest computations | Large on repeat runs: eliminates a full re-read/re-hash of the entire non-`-c` tree (measured 1 GB of pointless reads) | M | Medium: stale-mtime false hits after hld's own attribute writes (`hld.rs:204-210`); inode reuse; unbounded cache growth |
| 3 | **Single metadata pass: stat each path once and reuse the `Metadata` for filtering, inode/size bucketing and `file_hardlinks`** | 3.5 `statx`/file measured in the dedup run (3,512 for 1,000 files); sources `hld.rs:220`, `hld.rs:52`, `hld.rs:171`, `hld.rs:174`, `hld.rs:182` (`:174`/`:182` are the identical syscall on the same path) | 3.5 → ~1.5 `statx`/file (≈60 % fewer statx); ~1–2 s per million files extrapolated from the measured 2 µs/call warm | M | Low-medium: must re-stat the link target after `remove_file` because the inode changes |
| 4 | **Delete the `Mutex<HashMap>` inode map; pre-group candidates by `(dev, ino)` (sort + linear scan) before hashing** | `hld.rs:46`, `hld.rs:62`, `hld.rs:71`; measured `-j1` = 500 digests vs 584–693 at j8/j32 on the same tree; sys CPU 0.06 s → 0.47 s when going j1 → j32 on 20k files | Removes 17–39 % redundant full-file hashing in already-deduplicated trees and removes the lock entirely | M | Low: must keep `(dev, ino)` as the key (already done at `hld.rs:242-244`) so cross-device inode collisions stay correct |
| 5 | **Replace `io::copy` with `blake3::Hasher::update_reader` (64 KiB buffer) or an explicit large buffer** | `hld.rs:25`; measured 130,008 reads/GB (65 per 512 KiB file = std's 8 KiB buffer); `blake3-1.8.7/src/lib.rs:1471` → `io::copy_wide` with `[0; 65536]` (`src/io.rs:11`) | 8× fewer `read` syscalls (~130k → ~16.5k per GB); modest warm, meaningful on large files and cold/high-latency storage | S | Very low (one line; blake3 already ships the helper) |
| 6 | **Deduplicate the candidate path set once; make `-c` paths inputs, not extra dedup candidates; report only links actually made** | `hld.rs:51` (`chain(caches, paths)`), `hld.rs:201` (`metadata.len() * hardlinks.len()`), `hld.rs:192-199` (already-linked branch still counted); measured 140,913 vs 40,210 statx for `-c tiny tiny`; phantom "20.48 MB saved in the deduplication of 20000 files" | Removes a whole redundant pass (globbing + stat + link-attempt) for every overlapping cache path, and stops the misleading metric | S–M | Medium: changes user-visible output; `tests/tests.rs:62, 98, 310, 336` assert on the "saved … N files" string |
| 7 | **Stop pruning the cache with a `statx` per entry; drop the `Vec` re-collect and the `.cloned()`** | `hld.rs:113-119` (`collect::<Vec<_>>()` at `:115`, `.cloned()` at `:117`, `path.exists()` at `:118`); measured 23,513 statx for a run that touched only 500 files | Removes O(cache size) syscalls and allocations from every run — the dominant cost on cache-heavy runs (measured +0.10 s on the 20k run) | M | Medium: entries then never get garbage-collected; needs a bound/TTL or prune-on-lookup-miss |
| 8 | **Skip `restore_file_attributes()` for `Strategy::HardLink`** | `hld.rs:190`, `hld.rs:204-210`; measured 500 `chmod` + 500 `utimensat` for 500 hardlinks. `remove_file` + `hard_link` (`hld.rs:184`, `hld.rs:187`) keep the *same inode*, so atime/mtime/mode are already preserved | Removes 2 syscalls per deduplicated file; and avoids mutating the shared inode (which currently changes `dup[0]`'s mtime/mode too) — that mutation is also what will invalidate any mtime-based cache in #2 | S | Low for HardLink; **keep** for SymLink/RefLink where a new inode is created |
| 9 | **Cap rayon threads for the syscall-bound phases (separate pool or a sane default instead of `available_parallelism`)** | `main.rs:25-30` builds one global pool used by every phase; measured: `tiny` j1 0.13 s, j8 0.09 s, j32 0.07–0.10 s while sys CPU goes 0.08 → 0.38 s; strace per-`statx` cost rises from 2 µs serial to 13 µs at j32 | Small-to-medium wall-time win and a large kernel-CPU win on many-small-file trees | S–M | Low; must keep `-j` user override semantics (`cli.rs:42`) |
| 10 | **Cheaper `glob_to_files` plumbing: `Vec` instead of `VecDeque`, `extend` instead of `flatten().clone()`, and avoid the extra `symlink_metadata`** | `hld.rs:216`, `hld.rs:225`, `hld.rs:231` (one `PathBuf` clone per file), `hld.rs:219-224` | Small in absolute terms here (not separately measured); matters only for very large trees | S | Very low |
| 11 | **Replace the digest `HashMap<Hash, Vec<_>>` grouping with a sort of `(digest, path)` pairs** | `hld.rs:79-89` (HashMap + one `Vec` per digest; iteration order then decides which path is `dup[0]`, matching the open question in `README.md:212`) | Fewer allocations on large runs; makes `dup[0]` (the surviving file) **deterministic**, which is also a prerequisite for reproducible benchmarks | M | Low-medium: changes which duplicate survives in existing setups |
| 12 | **Treat a corrupt/incompatible cache as an error, not as an empty map** | `hld.rs:107` `bincode::deserialize_from(...).unwrap_or_default()` | Perf-relevant: a format change or truncated file silently turns every subsequent run into a full rehash with no diagnostic | S | Low, but it is a behaviour change (currently silently tolerant) |

---

## 3. Expanded detail for the top suggestions

### 3.1 Two-stage filtering: `(dev, size)` buckets, then prefix hash, then full hash

**What to change.** In `find_file_duplicates` (`hld.rs:49-76`), stop hashing `path_inos` unconditionally. `Metadata` is already in hand at `hld.rs:52`; extend the tuple built by `inos_m` (`hld.rs:242-244`) to `(dev, ino, len, mtime)`. Then: (a) group by `(dev, len)` and drop buckets of size 1; (b) for the survivors, hash a bounded prefix (e.g. first 64 KiB) plus the size and bucket again; (c) only for buckets with ≥2 members compute the full BLAKE3 used today.

**Why it helps.** Byte-for-byte identical files must have identical sizes, so a size-unique file is provably not a duplicate — yet hld reads and hashes it completely. Measured upper bound: `mixed` (2.5 GB, 5,000 files, all sizes unique, no duplicates) costs 0.39 s cold / 0.05 s warm and performs 5,000/5,000 full hashes; a correct pre-filter would hash **zero** bytes there. The `unique` 1 GB corpus is the same story at a smaller scale. Because the saving is bytes *not read*, it pays off most where hld is actually slow: cold data (0.39 s vs 0.05 s) and large files.

**Risks / correctness traps.** (1) The prefix stage must be a pre-filter only — two files can share a 64 KiB prefix and differ later; the final digest must still be computed before `hard_link`. (2) Empty and sub-prefix files need care (hash the whole thing when `len ≤ 64 KiB`). (3) Cache paths (`hld.rs:51`) must be included in the bucketing or a `-c` file can no longer serve as the match target for a `files` entry — that would break `tests/tests.rs:165-234` (`deduplication_with_cache`). (4) `hld.rs:53`'s `len() > 0` filter already handles empty files; keep it so empty files don't form one giant bucket.

**How to measure.** `hld -l debug -n -r fixture | grep -c "computing digest"` (digest ops) and `/usr/bin/time -f '%e %U %S'` before/after, on: (a) `mixed`-style corpora with all-unique sizes, (b) realistic corpora with a few duplicates among many unique files, (c) a corpus of large identical files. Run cold with `posix_fadvise(fd, 0, 0, POSIX_FADV_DONTNEED)` over the fixture first (that is how I did it) — no root needed.

### 3.2 Cache keyed by `(dev, ino, size, mtime)`, and return the whole live cache

**What to change.** `update_cache` currently deserializes a full `HashMap<PathBuf, Hash>` (`hld.rs:100-109`) but returns `new_digests` (`hld.rs:148`), which only contains the `-c` paths (`hld.rs:124`). Return `live_cache` instead, and change the key from `PathBuf` to a fixed-size `(dev, ino, size, mtime)` tuple built from the `statx` that `find_file_duplicates` already performs at `hld.rs:52`.

**Why it helps — this one is measured, not theoretical.** With `hld -c cdir unique` the second run recomputed **2,000 of 2,000** `files` digests even though a cache file existed, because the persisted cache is keyed only over `-c` paths. With `hld -c unique unique` the second run did **0** digest computations — proof the mechanism works but is only wired to `-c`. So today the cache only helps if the user manually passes the same paths twice, which is not what `README.md:57-66` advertises ("The cached digests of `stable` will then be reused at a latter `hld` call"). Keying by inode identity also survives renames and survives the hardlinking hld itself performs, and removes `PathBuf` hashing/allocation from the hot lookup at `hld.rs:66` (58 B/entry today, mostly path bytes).

**Risks / correctness traps.** This is the highest-risk suggestion in the list and I want to be explicit:
- **Stale hits are data loss.** Keyed by path with only an `exists()` check (`hld.rs:118`), a modified cached file already yields a stale digest today; adding `size`+`mtime` strictly *improves* that, but it is not a proof of unchanged content (in-place writes that preserve size and mtime, or deliberately backdated mtime). `README.md:62` sidesteps this by requiring cached globs be "guarenteed to *not* change". A `(dev,ino,size,mtime)` key is a stronger invariant, not a guarantee.
- **hld invalidates its own cache.** `restore_file_attributes` (`hld.rs:207-208`) calls `utimensat` + `chmod` through the new *hardlink*, which mutates the shared inode — i.e. it changes the mtime/mode of `dup[0]` and every other link in the group. Any mtime-based cache key is then invalidated for the whole group on the next run. Do §3.5 (skip attribute restore for HardLink) **before** or together with this, otherwise the new cache will churn.
- **Inode reuse** across a delete/recreate can theoretically resurrect an old digest; `size`+`mtime` make that improbable but not impossible. If you want a belt-and-braces option, keep the path in the key as a cheap discriminator.
- **Unbounded growth**: you can no longer prune by `exists()` without a stat, so you need a max entry count or prune-on-lookup-miss. Note `hld.rs:94` `cache_path.parent().unwrap()` also panics on a bare filename cache path (`HLD_CACHE_PATH=digests`), unrelated to speed but worth fixing while in there.

**How to measure.** Two consecutive runs of `hld -l debug -c <stable> <volatile>`; count `computing digest` lines in run 2 (currently equals the full `files` count; after the change it should approach 0 for unchanged files). Track cache file growth (`ls -l`) and per-run wall time on a 20k-file corpus.

### 3.3 One metadata pass instead of 3.5 `statx` per file

**What to change.** Carry `Metadata` (or at least `(dev, ino, len, mtime)`) from the walk through the pipeline instead of re-deriving it:
- `hld.rs:219-224`: `glob_to_files` re-`statx`-es every glob result to decide "is a regular file". `glob` 0.3.4 already uses `DirEntry::file_type()` (d_type from `readdir`, zero syscalls) internally (`glob-0.3.4/src/lib.rs:342-354`), but only yields `PathBuf`, so hld pays again. A `read_dir`-based walk (or `walkdir`) yields a `DirEntry` whose `file_type()` is free and whose `metadata()` you need anyway → **one** `statx` per file total.
- `hld.rs:171` re-stats `dup[0]` even though `hld.rs:52` already obtained the same `Metadata`.
- `hld.rs:174` and `hld.rs:182` call `fs::metadata(hardlink)` on the same path back to back; that is the same syscall twice, 1,000 extra `statx` in a 500-duplicate run. Reuse one value (and it must be taken *before* `remove_file` at `hld.rs:184`, which it already is).

**Why it helps.** Measured 3,512 `statx` for 1,000 files in the real dedup run, decomposed exactly as 1,000 (`:220`) + 1,000 (`:52`) + 500 (`:171`) + 500 (`:174`) + 500 (`:182`) + 12. Dropping `:220`, `:171` and `:182` leaves ~1,500 (the target's inode genuinely must be re-read after linking decisions). For many-small-file trees this is the largest pure-syscall saving available, and the tiny-file timings show hld is syscall-bound there (0.11 s at j1 with 120k syscalls).

**Risks / correctness traps.** (1) `glob` gives *pattern filtering* for free (`**`, `[abc]`, escapes); a hand-rolled `read_dir` walk has to reimplement `glob::Pattern::matches` per component or take a dependency (`walkdir` + `glob::Pattern`). (2) `glob::glob` uses `MatchOptions { require_literal_leading_dot: false }` by default (`glob-0.3.4/src/lib.rs:49`), so `-r` already descends into `.git/`, `.cache/`, `node_modules/` (`main.rs:33` builds `dir/**/*`, `cli.rs:30`). A rewrite must preserve that behaviour — or better, add an `--exclude` (a scope/perf footgun today, **not quantified** in this review). (3) `hld.rs:219-224` deliberately uses `symlink_metadata`, so symlinks are excluded; `hld.rs:52` and `hld.rs:174` use following `metadata`. Do not accidentally merge those two semantics.

**How to measure.** `strace -f -c hld -n -r fixture | grep statx` before/after (I reproduced 4,004 / 40,204 / 3,512 / 140,913 from the model, so the count is a reliable proxy), plus wall time on a 20k × 1 KiB tree where the syscalls dominate.

### 3.4 Kill the `Mutex<HashMap>` — pre-group by inode

**What to change.** Sort `path_inos` by `(dev, ino)` (cheap: `par_sort` on an already-built `Vec`, `hld.rs:50`), collapse runs of equal inodes to one canonical path, hash only that path, then fan the digest back out to the group. No shared mutable map, so `hld.rs:46`, `hld.rs:62`, `hld.rs:71` all disappear.

**Why it helps — measured, twice.**
1. **The current dedup loses a race and re-reads whole files.** On an already-hardlinked tree (500 inode pairs), `-j1` produces exactly 500 digest computations; `-j8` produced 690 and 693; `-j32` produced 584, 658 and 684. So 17–39 % of full-file hashes are pure duplicate work in exactly the situation hld is re-run most often (a mostly-deduplicated tree). With 512 KiB files that is ~90–100 MB of extra reads per 501 MB corpus.
2. **The lock is contended.** On 20k tiny files, kernel CPU rises from 0.06–0.08 s (j1) to 0.38–0.51 s (j32) for the same ~120k syscalls; strace shows per-`statx` cost jumping from ~2 µs to ~13 µs. Rayon + a global mutex over 40,000 lock acquisitions is the plausible cause (inference — I did not isolate it with `perf`, since `perf` was not run).

**Risks / correctness traps.** Determinism of *which* path is hashed per inode becomes well defined (nice side effect: reproducible runs). Keep `(dev, ino)` — not `ino` alone — as the key so two filesystems' colliding inode numbers don't merge (`hld.rs:175` already relies on `dev` equality for linking). Do not "optimize" by assuming `hld.rs:62`'s read-mostly path is cheap: it is a full mutex lock per item, not a lock-free lookup.

**How to measure.** Re-run my already-linked-tree experiment and count `computing digest` lines per thread count; a correct implementation yields the same count at j1 and j32.

### 3.5 `update_reader` instead of `io::copy` (8 KiB → 64 KiB)

**What to change.** `hld.rs:23-25` → `hasher.update_reader(&mut file)?`. Available in the pinned dependency: `blake3 = 1.8.7` (`Cargo.lock`), `blake3-1.8.7/src/lib.rs:1471`, which calls `io::copy_wide` with a `let mut buffer = [0; 65536]` (`blake3-1.8.7/src/io.rs:10-11`) and also handles `ErrorKind::Interrupted`.

**Why it helps.** Measured 130,008 `read` syscalls for 1 GB with 2,000 × 512 KiB files — 65 per file, exactly `512 KiB / 8 KiB + 1`, i.e. std `io::copy`'s 8 KiB buffer. A 64 KiB buffer makes it ~16.6k. Kernel time for those reads is a real share of the single-thread run (warm j1: 0.07–0.11 s of `sys` CPU out of 0.28–0.38 s wall). It also removes the extra EOF `read` for small files? No — it does not; the terminating `Ok(0)` read still happens (measured 2 reads per 1 KiB file). If you want to kill that too, read `len` bytes based on the size you already know from the walk.

**Risks / correctness traps.** None material. Don't be tempted by blake3's `update_rayon` / `update_mmap_rayon` (needs the `rayon`/`mmap` crate features, both off in `Cargo.toml:31`): hld already parallelizes at file level, so per-file threading oversubscribes, and blake3's own documentation warns `update_rayon` is *slower* for inputs under ~128 KiB — and my `tiny`/`mixed` measurements show most real candidates are in that range.

**How to measure.** `strace -f -c ... | grep " read "` before/after (130,008 → ~16,600 expected) and `hld -j1 -n -r unique` wall time.

### 3.6 Overlapping `-c`/`FILE`: stop the phantom work and the phantom metric

**What to change.** Build one candidate set (deduplicate paths across `caches` and `paths` once, e.g. during `glob_to_files`), keep `-c` paths as *cache inputs* rather than as a second copy in the dedup candidate list (`hld.rs:51`), and at `hld.rs:201` return `metadata.len()` only for links actually created rather than `metadata.len() * hardlinks.len()`.

**Why it helps.** Measured: `hld -c tiny tiny` executes **140,913 `statx`** versus **40,210** for the same tree without `-c` — 3.5× the syscalls — and it prints `20.48 MB saved in the deduplication of 20000 files` while hardlinking nothing. Re-running on a genuinely already-linked tree again printed `262.14 MB saved in the deduplication of 500 files`. Both the wasted work and the misleading metric come from the same two lines. This also matters for benchmarking any other suggestion here: until the metric is honest, "bytes saved" cannot be used as a proxy.

**Risks.** `tests/tests.rs:62, 98, 310, 336` assert exact "… saved in the deduplication of 1 files" strings, so the accounting change must keep the single-duplicate case identical. Also note `hld.rs:175` intentionally skips cross-device pairs (`hinode.0 == inode.0`) — those must not count as saved either.

**How to measure.** `hld -c X X` vs `hld -c Y X` on the same tree, compare `strace -c` statx totals and the printed totals.

### 3.7 Cache maintenance: no per-entry `statx`, no `clone()` of the whole map

**What to change.** `hld.rs:113-119` currently: `into_iter().collect::<Vec<_>>()` → `par_iter().cloned()` → `filter(path.exists())` → `collect()`, i.e. a full re-allocation of the map plus one `statx` per cache entry, every run. `hld.rs:134` then `live_cache.extend(new_digests.clone())` — a wholesale clone of a `HashMap<PathBuf, Hash>` purely to merge.

**Why it helps.** Measured: a run against a 20,500-entry cache touching only 500 files performed **23,513 `statx`** (~20,000 of them pure pruning). And on the 20k-file corpus, going from "no cache" (0.07–0.08 s) to "warm cache" (0.17–0.18 s) costs **+0.10 s (+140 %)** even though all digests were hits and no cache rewrite occurred. Extrapolation (not measured): at 1M entries that is ~1M `statx` per run plus a ~58 MB deserialize/rewrite (`hld.rs:140-141`, 58.4 B/entry measured at 20k entries).

**Risks.** Without `exists()` pruning the cache grows forever; you need an entry bound, a TTL, or lazy pruning when a lookup misses. If you adopt §3.2, `exists()` pruning becomes impossible anyway (there is no path to check), so the two changes must be designed together.

**How to measure.** `hld -l debug -c small -C bigcachefile small | grep "saving updated"` + `strace -c | grep statx`, with a cache built from a larger tree (I built mine with `hld -c tiny -C c3 tiny`, 1.18 MB).

### 3.8 Skip `restore_file_attributes` for hardlinks

**What to change.** Guard `hld.rs:190` (or the body at `hld.rs:204-210`) so the attribute restore runs only for `Strategy::SymLink` / `Strategy::RefLink`. `remove_file` (`hld.rs:184`) + `fs::hard_link` (`hld.rs:187`) recreate a link to the **same inode**, so atime/mtime/mode/owner are already exactly the destination's old values (the destination's *path* attributes were never separate).

**Why it helps.** Measured 500 `chmod` + 500 `utimensat` in a 500-link run — 2 syscalls per deduplicated file, pure waste for HardLink. Worse than waste: because utimensat/chmod go through the new hardlink, they mutate the shared inode and therefore change `dup[0]`'s mtime and permissions as well — the opposite of "restore the destination's attributes". That invalidation is also the thing that would make a mtime-keyed cache (§3.2) thrash.

**Risks.** Do **not** apply this to SymLink (new inode, attributes genuinely must be set — `hld.rs:207` `set_symlink_file_times` exists for exactly that) or to RefLink (`reflink_copy::reflink`, `hld.rs:188`, creates a new inode). I did not test the RefLink path at all — this filesystem is ext4, so I cannot claim anything about btrfs reflink behaviour.

**How to measure.** `strace -f -c ... | grep -E "chmod|utimensat"` before (500/500) and after (expected 0/0) on the 500-pair fixture; also `stat -c '%Y %a'` on both members of a pair before and after a run to confirm nothing drifts.

### 3.9 Thread-count policy for the I/O-bound phases

**What to change.** `main.rs:25-30` builds one global rayon pool from `-j` (or rayon's default = all 32 CPUs). Use a smaller pool (or `rayon::scope`-free serial loop) for the metadata/glob phases and keep the big pool for hashing; or make the default `min(available_parallelism, 8)` and document it (`cli.rs:42`, `README.md:112`).

**Why it helps.** Measured on 20k × 1 KiB files: j1 0.13 s, j2 0.13, j4 0.10, j8 0.09, j16 0.09, j32 0.10 — i.e. **no wall-time benefit beyond ~8 threads**, while `sys` CPU grows 0.08 → 0.38 s and `user` CPU 0.04 → 0.13 s. On the 1 GB large-file corpus the scaling is real (j1 0.38 s → j16 0.03 s), so the right number genuinely depends on file sizes; a fixed "all cores" default is wrong for the small-file case.

**Risks.** Autotuning file sizes adds complexity and a heuristic that can be wrong on slow storage. Cold-storage behaviour is **unmeasured** here (see §5) — on a spinning disk more concurrency may still help because of queue depth.

**How to measure.** The `-j` sweep I ran (`for j in 1 2 4 8 16 32; do /usr/bin/time -f "%e %U %S" hld -j$j -n -r fixture; done`) on both a small-file and a large-file fixture, warm and cold.

### 3.10 Grouping by sorted digests instead of a `HashMap`

**What to change.** `hld.rs:79-89` builds `HashMap<Hash, Vec<&PathBuf>>` (one `Vec` allocation per distinct digest, 20,000 allocations on my `tiny` run) and then relies on HashMap iteration order to pick which path becomes `dup[0]` in `hld.rs:157`. Collect `(digest, path)` pairs, `par_sort` them (paths are already sorted by `hld.rs:232-233`, so equal digests stay in a deterministic path order), and slice adjacent runs of equal digests.

**Why it helps.** Fewer allocations and better locality for the grouping step; it also makes the surviving file deterministic, which is what `README.md:212` is still asking about. Deterministic output is a prerequisite for measuring any other optimization with a diff, and it makes re-runs idempotent.

**Risks.** Changing which duplicate survives could change user-visible behaviour where a group has members with different ownership/permissions (hld currently picks an arbitrary one). Sorting 20k–1M pairs is `O(n log n)` but on 32-byte keys — cheap compared with a syscall.

**How to measure.** Count allocations/time indirectly by comparing wall time on the 20k tree, and check determinism by running the same dry run twice and diffing the `-l debug` output.

---

## 4. Quick wins vs structural changes

**Quick wins (low risk, small diff, days at most):**
- `update_reader` for the 8 KiB buffer problem (`hld.rs:25`) — measured 130k reads/GB.
- Delete the duplicated `fs::metadata(hardlink)` (`hld.rs:174` vs `hld.rs:182`).
- Skip attribute restore for HardLink (`hld.rs:190`, `hld.rs:204-210`) — measured 2 syscalls per deduped file.
- Stop the `new_digests.clone()` at `hld.rs:134`; merge without cloning.
- `Vec` instead of `VecDeque` and `extend` instead of `flatten().clone()` in `glob_to_files` (`hld.rs:216`, `hld.rs:231`).
- Honest accounting at `hld.rs:201` (count only created links) — also makes benchmarks trustworthy.
- Turn the silent `unwrap_or_default()` cache failure into an error (`hld.rs:107`), and fix `cache_path.parent().unwrap()` (`hld.rs:94`).

**Structural (the actual speedups):**
- Size/prefix pre-filtering before hashing (§3.1).
- Inode-keyed cache returned to the caller so non-`-c` files benefit (§3.2) — this is currently the largest *algorithmic* miss I found, and it is measurable today.
- Single metadata walk shared by globbing, filtering, bucketing and linking (§3.3).
- Pre-grouping by inode instead of a lazily-populated global mutex (§3.4).
- Phase-appropriate thread pools (§3.9).

The two structural items that would change the tool's behaviour most are §3.1 and §3.2; I would land them as separate changes with separate benchmarks.

---

## 5. What NOT to do / likely false optimizations

1. **`opt-level = "z"` → `3` is *not* the free speedup it looks like** (`Cargo.toml:45`). I built the identical source with `CARGO_PROFILE_RELEASE_OPT_LEVEL=3` in a separate `CARGO_TARGET_DIR`: binary 933,536 → 1,168,920 bytes (**+25 %**), 1 GB warm j1 0.29 s (z) vs 0.28 s (o3), 1 GB warm j32 0.02 s both, `mixed` 2.5 GB j32 0.05 s both, `tiny` j1 0.11 s both, `tiny` j32 0.07–0.08 s (z) vs 0.06–0.07 s (o3, ≈10 % and at the edge of my run-to-run noise). Reason: the hot hashing loop is blake3's own SIMD/asm, which `opt-level` barely affects. Meanwhile `README.md:192-193` explicitly optimizes for a small UPX-able binary. Verdict: keep `lto = true` and `codegen_units = 1` (`Cargo.toml:46-47`); do not expect anything from changing `opt-level`, and if you do change it, treat it as a size trade-off, not a speed win.
2. **Do not parallelize the linking loop** (`hld.rs:156-159`). Measured: dry run 0.05 s vs real run 0.04 s on 500 pairs; 500 `unlink` + 500 `linkat` + 1,000 attribute syscalls did not move the wall time. This phase is noise until you have hundreds of thousands of duplicates.
3. **Do not switch hash functions.** BLAKE3 measures ≈4–5 GB/s/core here; the bottleneck is bytes read and syscalls, not hash throughput. Swapping to a weaker/faster hash buys nothing measurable and loses the collision-safety argument in `README.md:27-28`.
4. **Do not add per-file multithreaded hashing** (`update_rayon`, `update_mmap_rayon`, `mmap`). Both blake3 features are disabled in `Cargo.toml:31`, and blake3's own docs warn the rayon path is slower below ~128 KiB. My fixtures show most candidate files are small; the file-level rayon at `hld.rs:59-60` already saturates the machine (1 GB in 0.02 s at j32).
5. **Do not "fix" the cache by tuning `-j`.** Measured 0 digest reuse for non-`-c` files (2,000/2,000 on run 2) — that is a data-flow bug at `hld.rs:148`, not a scheduling problem.
6. **Do not trust the printed "saved" number as a benchmark signal** — it counts already-linked and cross-device-skipped files (`hld.rs:201`, `hld.rs:192-199`, `hld.rs:175`) and counts self-groups created by `-c`/`FILE` overlap (`hld.rs:51`).
7. **Do not micro-tune `-j` upward on many-small-file trees** — measured regression in CPU time (0.08 → 0.38 s sys) with no wall-time gain past j8.
8. **Do not replace `path.exists()` pruning with a "cheap" second stat** — pruning is already one stat per cache entry per run (`hld.rs:118`, 23,513 statx measured on a 500-file run); any fix must *remove* stats, not add them. The `(dev,ino,size,mtime)` validation in §3.2 is free precisely because `hld.rs:52` already stats the file.

---

## 6. Open questions / unknowns that need profiling

1. **Cold, real storage.** My cold runs used `posix_fadvise(DONTNEED)` on a warm NVMe/ext4 box (1 GB: 0.16 s at j32, 0.28 s at j1; 2.5 GB: 0.39 s). A spinning disk or a busy/shared volume would shift the ranking further toward I/O and possibly change the optimal thread count (queue depth). I could not drop the whole page cache (`/proc/sys/vm/drop_caches` needs root) and I did not test HDD/NFS/btrfs.
2. **Behaviour at 1M-file and 1M-cache-entry scale.** Everything here is ≤20k files / ≤20.5k cache entries. The 1M-entry numbers (~1M pruning stats, ~58 MB cache file, 58.4 B/entry measured at 20k) are **extrapolations**, not measurements.
3. **`-r` traversal scope is unquantified.** `main.rs:33` builds `dir/**/*` and `glob::glob` (`hld.rs:217`) uses `require_literal_leading_dot: false` by default (`glob-0.3.4/src/lib.rs:49`), so `.git/`, `node_modules/`, `~/.cache/` are all traversed and hashed. How much of a real invocation's time is spent on directories the user did not intend is unmeasured, and there is no `--exclude` in `cli.rs`.
4. **Where the j1→j32 CPU blow-up actually comes from.** I attributed it to the `Mutex<HashMap>` at `hld.rs:46/62/71` plus syscall contention; I did not run `perf`/`perf stat`, so the split between mutex contention, page-cache contention and rayon overhead is an inference. A `perf stat -e syscalls:sys_enter_statx` + contention profile would settle it.
5. **atime write-back cost.** The filesystem here is `relatime`, which masks it. hld reads every candidate in full (`hld.rs:25`); on a strict-atime mount that is extra metadata writeback. Unmeasured; `O_NOATIME` is also an option with ownership constraints.
6. **RefLink strategy.** Untested — this is ext4, so `reflink_copy::reflink` (`hld.rs:188`) is expected to fail; I make no claim about its cost or about §3.8's applicability there.
7. **Whether cache paths *should* be dedup candidates.** `hld.rs:51` includes them; `tests/tests.rs:165-234` depends on that behaviour. Any fix to the overlap problem must preserve "a `-c` file may be the file we link onto", otherwise the cache feature loses its purpose.
8. **The README benchmark is not comparable to mine** (`README.md:15`: 0.47 s for 896 MB + 912 MB on a 2017 laptop). Any before/after claim should be reproduced on an AVX2-only machine, since the ~4–5 GB/s/core hashing I measured here is AVX-512-specific and could hide a real regression in the hashing stage on older CPUs.

---

## 7. Reproducing my measurements

All fixtures lived in the session workspace (not the repo). The essential commands:

```bash
H=target/release/hld                      # built from HEAD with the committed profile
# fixture (unique 512 KiB files, no duplicates)
python3 -c 'import random;random.seed(1234);b=random.randbytes(1<<30);[open(f"unique/f{i:04d}.bin","wb").write(b[i*2**19:(i+1)*2**19]) for i in range(2000)]'
/usr/bin/time -f "%e %U %S" $H -n -r -C cachefile unique          # wall/user/sys
$H -l debug -n -r -C cachefile unique 2>&1 | grep -c "computing digest"   # hash ops
strace -f -c $H -j1 -n -r -C cachefile unique                      # syscall counts
# racy inode dedup: count digests on an already-linked tree per thread count
for j in 1 8 32; do $H -j$j -n -l debug -r -C none dups2 2>&1 | grep -c "computing digest"; done
# cache usefulness for non -c paths (expect: run2 still hashes all `files`)
$H -l debug -r -c cdir -C c2 unique >r1.log 2>&1; $H -l debug -r -c cdir -C c2 unique >r2.log 2>&1
grep -c "computing digest" r1.log r2.log
# overlapping -c/FILE stat explosion
strace -f -c $H -n -r -C bigcachefile -c tiny tiny 2>&1 | grep statx
strace -f -c $H -n -r -C fresh tiny 2>&1 | grep statx
# cold runs (no root needed)
python3 dropcache.py unique   # posix_fadvise(fd,0,0,POSIX_FADV_DONTNEED) over the tree
# opt-level comparison, no repo files touched
CARGO_TARGET_DIR=../target3 CARGO_PROFILE_RELEASE_OPT_LEVEL=3 cargo build --release
```

Baseline state after this review: repo unchanged; `cargo build --release` up to date; `cargo test` → 22 passed, 0 failed.
