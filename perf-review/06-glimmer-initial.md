# Independent performance review — hld (unsloth/glimmer, 2026-12-20)

Independent review by model `unsloth/glimmer`. No file under `perf-review/`
was read. No source code was modified. Every claim below is grounded in the
files cited; where a claim depends on a library/runtime behaviour that cannot
be verified from this repository alone, it is flagged as **unverified**.

Verification actually performed (only): `cargo test --quiet` on the
unmodified tree — 1 + 12 + 9 = 22 tests passed. No benchmark was run, no
profile was taken, and no timing in this document is measured. All
"expected impact" ratings are reasoned estimates from the code shape, not
measurements. The only timing in the repo, `README.md:11-15` (896 MiB +
912 MiB in 0.47 s on a 2017 laptop), is an unverified anecdote with no
fixture or script to reproduce it.

## Hot path / where time actually goes (with evidence)

The pipeline is strictly sequential at the top level:

1. `src/main.rs:42-43` — `glob_to_files` for the file globs, then separately
   for the cache globs (two sequential calls, each internally parallel).
2. `src/main.rs:46` — `hardlink_deduplicate`, which calls
   `find_file_duplicates` (`src/hld.rs:152-159`).
3. `find_file_duplicates` (`src/hld.rs:41-90`) does, in order:
   `update_cache` (`src/hld.rs:47`) → sequential `fs::metadata` scan
   (`src/hld.rs:50-56`) → parallel digest computation (`src/hld.rs:59-76`)
   → sequential digest grouping (`src/hld.rs:79-89`).
4. `hardlink_deduplicate` then calls `file_hardlinks` sequentially for each
   duplicate group (`src/hld.rs:156-159`).

Consequences that follow directly from the code (not from profiling):

- **Hashing is the only work that reads file contents**, and it happens in
  exactly two places, both via `file_digest` (`src/hld.rs:21-28`):
  inside `update_cache` for cache-glob paths (`src/hld.rs:124-132`) and
  inside the main digest loop (`src/hld.rs:67-70`). For a cold cache and
  large files this is presumably dominant; for many tiny files the
  metadata/glob/lock overhead below is presumably comparable. **Which
  regime dominates has not been measured** — see "Open questions".
- **Hashing is done twice in wall-clock structure even when each file is
  hashed once**: `update_cache` runs a full parallel phase first
  (`src/hld.rs:47`, `src/hld.rs:125`), then the main loop runs a second
  parallel phase (`src/hld.rs:59`). The second phase skips cache paths only
  because `update_cache` returns digests for exactly the paths it was
  given (`src/hld.rs:148`), which the main loop then looks up
  (`src/hld.rs:66`). This two-phase shape is also acknowledged in the repo:
  `README.md:211` lists "factorize the computation of the digest in the
  cached and non cached files" as a TODO.
- **Every non-empty file is fully hashed**, regardless of whether any other
  file could possibly match it. The metadata scan already learns each
  file's length (`src/hld.rs:52-54`) but discards it except for the
  `len() > 0` filter (`src/hld.rs:53`). There is no size grouping.
- **Already-hardlinked files can be hashed more than once.** The main loop
  guards this with a shared `Mutex<HashMap>` keyed by `(dev, ino)`
  (`src/hld.rs:46`, `src/hld.rs:62-72`), but the check-then-insert is not
  atomic: two threads hashing the same inode can both miss, both hash, and
  both insert. `update_cache` has no inode guard at all
  (`src/hld.rs:124-132`), so cache paths that are already hardlinks to each
  other are each read and hashed.
- **Metadata syscalls are serial and duplicated.** The metadata scan is a
  plain sequential `for` loop (`src/hld.rs:50-56`). `file_hardlinks`
  stats the source (`src/hld.rs:171`), stats each destination via
  `inos()` (`src/hld.rs:174`, `src/hld.rs:238-240`), then stats the same
  destination again for `dest_metadata` (`src/hld.rs:182`). `update_cache`
  additionally `path.exists()`-stats every cache entry
  (`src/hld.rs:118`), and `glob_to_files` stats every matched path with
  `symlink_metadata` (`src/hld.rs:220-224`).
- **Globbing is parallel only across globs, not within a glob.**
  `glob_to_files` is `par_iter` over the glob *strings*
  (`src/hld.rs:214-215`); the `glob::glob` walk inside is a single-threaded
  iterator (`src/hld.rs:218-227`). The `-r` path builds exactly one glob
  per directory (`src/main.rs:40-44`), so the common recursive case gets
  one thread for the whole traversal.
- **The release profile optimises for size, not speed** (see suggestion 6):
  `Cargo.toml:44-50` sets `opt-level = "z"`, `lto = true`,
  `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`. The
  README's release instructions (`README.md:186-189`) even suggest `upx
  --ultra-brute`, confirming size is the stated goal.
- **The cache is keyed by path alone.** `update_cache`'s map is
  `HashMap<PathBuf, Hash>` (`src/hld.rs:92`, `src/hld.rs:103-111`), looked
  up by path only (`src/hld.rs:127-129`, `src/hld.rs:66`). A file replaced
  in place at the same path silently reuses a stale digest. This is a
  correctness hole that also costs speed when "fixed" naively (re-hash
  everything); validating against `(dev, ino, size, mtime)` costs one
  `stat` per hit instead of a full read.

Secondary (correctness, only where it touches speed): `file_hardlinks`
returns `metadata.len() * hardlinks.len()` unconditionally
(`src/hld.rs:201`), counting destinations that were already hardlinked
(`src/hld.rs:174-176`), destinations skipped on a different device
(`src/hld.rs:174`), and dry runs (`src/hld.rs:183`) — so the reported
"bytes saved" is not measured. `update_cache` silently discards a corrupt
cache via `unwrap_or_default()` (`src/hld.rs:107`) and swallows open
errors with `.ok()` (`src/hld.rs:104-106`), turning a cache problem into a
full re-hash with no diagnostic.

## Ranked suggestions

| # | Suggestion | Evidence (file:line) | Expected impact | Effort | Risk |
|---|------------|----------------------|-----------------|--------|------|
| 1 | Group by file size first; hash only size collisions | `src/hld.rs:50-56` (len discarded), `src/hld.rs:59-76` (hashes all) | High when many unique sizes (typical build trees); zero when all files share a size | Low–medium | Low |
| 2 | Pre-dedup by `(dev, ino)` sequentially before hashing; delete the `Mutex<HashMap>` | `src/hld.rs:46`, `src/hld.rs:62-72` | Medium–high for already-linked trees (e.g. `~/.m2`); removes lock contention + duplicate-hash race | Low | Low |
| 3 | Unify cache + main hashing into one pass; inode-dedup inside `update_cache`; skip `update_cache` when `caches` is empty | `src/hld.rs:47`, `src/hld.rs:92-148`, `src/hld.rs:124-132`, `README.md:211` | Medium (one parallel phase, no redundant cache hashing, no cache IO on no-`--cache` runs) | Medium | Medium |
| 4 | Hash with a large explicit buffer via `Hasher::update`; benchmark `mmap` / intra-file parallelism only for huge files | `src/hld.rs:21-28` (`io::copy`) | Medium for large files on spinning/disk-bound or slow IO; small if already page-cache-hot | Low (buffer), high (parallel hash) | Low (buffer), high (parallel) |
| 5 | Validate cache entries by `(dev, ino, size, mtime)`; return the full live cache instead of a clone | `src/hld.rs:92`, `src/hld.rs:127-129`, `src/hld.rs:134`, `src/hld.rs:148` | Medium correctness win; small speed win (one clone removed); enables safe cache trust | Medium | Medium (format change) |
| 6 | Try `opt-level = 3` (keep LTO, `codegen-units = 1`); verify BLAKE3 SIMD dispatch / `target-cpu` | `Cargo.toml:44-50`, `Cargo.toml:31` | Unknown — could be measurable for hash-bound runs; could be noise | Trivial to try | Low (binary size grows) |
| 7 | Parallelise the metadata scan; reuse one `stat` per destination in `file_hardlinks` | `src/hld.rs:50-56`, `src/hld.rs:171-182`, `src/hld.rs:238-240` | Low–medium for many-file / slow-FS runs; negligible on page-cache-hot ext4 | Low | Low |
| 8 | Parallelise glob traversal within a glob (or replace `glob` walk); dedup glob strings before walking | `src/hld.rs:212-233`, `src/main.rs:40-44` | Medium for deep/large trees with one `-r` glob; low for flat `*.txt` | Medium–high | Medium (glob semantics) |
| 9 | Use a faster integer/32-byte hasher for the two grouping maps; stop cloning in the cache prune | `src/hld.rs:46`, `src/hld.rs:79-84`, `src/hld.rs:113-120`, `src/hld.rs:134` | Low (only matters when hashing is already cheap, e.g. many tiny files) | Low | Low |
| 10 | Hold the cache lock only for read/write, not hashing; write cache atomically (temp + rename) | `src/hld.rs:98-99`, `src/hld.rs:124-145` | Low for single runs; medium for concurrent runs / crash safety | Low–medium | Low |

### 1. Group by file size before hashing

**What to change.** Keep the metadata scan (`src/hld.rs:50-56`) but retain
`len()` alongside `(dev, ino)`. Bucket paths by length; only hash buckets
with ≥2 *distinct inodes* (after suggestion 2). Buckets of size 1 (and all
zero-length files, already filtered at `src/hld.rs:53`) are never read.

**Why it helps.** A digest can only collide between equal-length files, so
this is a necessary-condition pre-filter with zero false negatives. In a
build tree where most files have unique sizes, most reads disappear. The
metadata needed is already fetched — the change is purely using it.

**Risks / correctness traps.** The bucket key must be length only (not
length + name, etc.). Order must be preserved enough that `dup[0]` remains
a cache path when one exists: `chain(caches, paths)` at `src/hld.rs:50`
currently makes cache paths first, and `hardlink_deduplicate` links
everything to `dup[0]` (`src/hld.rs:157`). If buckets are hashed in
parallel and results re-collected, restore cache-first order before
grouping, or the "keep the cache file as the link target" behaviour
changes silently. Also do not apply this to `update_cache`'s cache-warming
semantics: cache files must be hashed even if unique, or the cache never
warms (see suggestion 3).

**How to measure.** Fixture: 1,000 files of random unique sizes (1 KiB–1 MiB)
plus 50 duplicated pairs, cold cache, `hyperfine --warmup 1 './target/release/hld "dir/*"'`
with `-j1` and default `-j`; count `debug: computing digest` lines
(`src/hld.rs:23`) before/after — they should drop from ~1,050 to ~100.
Repeat with all files forced to the same size to confirm no regression.

### 2. Pre-dedup by `(dev, ino)` sequentially; delete the `Mutex<HashMap>`

**What to change.** The metadata scan is already sequential
(`src/hld.rs:50-56`). Build a `HashMap<(u64, u64), usize>` from inode to a
representative index there, keep only representatives for the parallel
hash phase (`src/hld.rs:59-76`), then expand digests back to all paths
sharing an inode when grouping (`src/hld.rs:79-89`). Delete
`ino_map` (`src/hld.rs:46`) and both lock sites (`src/hld.rs:62`, `71`).

**Why it helps.** Every task currently locks twice (get at
`src/hld.rs:62`, insert at `src/hld.rs:71`) on a single global mutex, with
`.unwrap()` panics on poison. With many small files the lock, not the hash,
is the serial bottleneck, and the check-then-insert race means the same
inode can still be hashed twice — the exact case (already-hardlinked
trees) this map exists to prevent. Sequential pre-dedup makes the
deduplication exact and lock-free.

**Risks / correctness traps.** Expansion must happen *before* the
`v.len() >= 2` filter (`src/hld.rs:86-89`): two paths on one inode are
already duplicates of each other and must be reported as such (they are
already linked, so `file_hardlinks` will skip them at `src/hld.rs:174`,
but the grouping must not drop them in a way that changes counts).
Preserve cache-first ordering (see suggestion 1).

**How to measure.** Fixture: 500 files all hardlinked from one original
plus 500 unique files; `hyperfine` cold-cache run, and `RUST_LOG=debug`
count of `computing digest` lines (should be ~501, not ~1,000). Compare
`-j1` vs `-jN`: the current code's gap should shrink after the change.

### 3. Unify cache and main hashing into one pass

**What to change.** Merge `update_cache` (`src/hld.rs:92-148`) and the
main digest loop (`src/hld.rs:59-76`) into a single pass over
`chain(caches, paths)`: collect metadata once (with suggestion 2's inode
dedup), serve cache hits, hash the rest once, then write the cache once.
Apply inode dedup inside the cache phase too — today `update_cache`
hashes every cache path independently (`src/hld.rs:124-132`). Also skip
`update_cache` entirely when `caches.is_empty()`: today every run, even
with no `-c`, creates the cache dir, creates/truncates a lock file,
loads and prunes the whole cache (`src/hld.rs:94-99`, `103-120`), only to
return an empty map (`src/hld.rs:124-148`).

**Why it helps.** One parallel phase instead of two, one metadata scan
instead of metadata + `path.exists()` (`src/hld.rs:118`), and no hashing
of cache files that are already hardlinks to each other. This is the
`README.md:211` TODO, and it subsumes suggestions 1, 2, and 5's
validation (the single metadata scan supplies `size`/`mtime`/`ino`).

**Risks / correctness traps.** `update_cache` currently returns only
digests for the paths it was given (`src/hld.rs:148`), and the main loop
relies on that (`src/hld.rs:66`). A unified pass must keep the "cache
files are hashed even when unique" warming semantics distinct from the
"regular files are only hashed on size collision" rule (suggestion 1).
The lock must still be held across the load → hash → save sequence for
correctness under concurrency unless suggestion 10 is done first.
`--dry-run` must still not write the cache (`src/hld.rs:138-143`) while
still benefiting from warm-cache hits.

**How to measure.** Fixture: 200 cache files (100 already hardlinked
pairs) + 200 regular files, warm and cold cache; count `computing digest`
lines and wall time with `hyperfine`. Expect the cold-cache digest count
to drop by the number of redundant hardlinked cache files. Run the
existing `deduplication_with_cache` test (`tests/tests.rs:180-240`) —
it asserts exactly which files are (not) hashed on a warm run.

### 4. Large-buffer hashing instead of `io::copy`; treat `mmap`/parallel hashing as a separate experiment

**What to change.** Replace `io::copy(&mut file, &mut hasher)`
(`src/hld.rs:25`) with an explicit loop: read into a reused
`Vec<u8>` of, say, 256 KiB–1 MiB and call `hasher.update(&buf[..n])`.
Keep `file_digest`'s signature. Only after measuring, consider `mmap`
for files above a threshold, and only for very large files consider
splitting a file into chunks hashed by separate threads and combined —
BLAKE3's tree mode makes this possible in principle, but the crate's
public API and the combination cost are **unverified from this repo**.

**Why it helps.** `io::copy` feeds the hasher through the `Write` trait
with the standard library's small internal buffer (exact size
**unverified** — no `rust-src` component is installed here to confirm
it). That means many small `read()` syscalls per file, each going through
a `Write` call, instead of large sequential reads. Large reads let the
kernel readahead and let BLAKE3 process full chunks. The gain is largest
when the file is not already in the page cache (first run, cold disk);
when everything is cached, expect little.

**Risks / correctness traps.** Buffer size is a memory-vs-throughput
tradeoff multiplied by thread count (`-j`): 1 MiB × 32 threads = 32 MiB,
acceptable; 16 MiB × 32 is not. Reuse one buffer per thread/task, do not
allocate per chunk. `mmap` adds failure modes (files that shrink, special
files, `MAP_FAILED`) and page-fault cost for small files — gate it behind
a size threshold and fall back to `read`. Intra-file parallelism changes
the hash only if the tree combination is done exactly as BLAKE3 specifies;
a wrong combine silently produces wrong digests that still "work" until
two different files collide. Do not attempt it without a differential
test against `file_digest` on random files.

**How to measure.** Fixture: one 2 GiB file and 20 × 100 MiB files, run
twice (cold: `sync; echo 3 > /proc/sys/vm/drop_caches` if permitted;
warm: immediately after). `hyperfine` before/after the buffer change,
`-j1` and default. If cold and warm timings are identical, IO is not the
bottleneck and this suggestion is a false optimisation — stop.

### 5. Validate cache entries by `(dev, ino, size, mtime)`; return the full live cache

**What to change.** Change the cache value from `Hash` to a small struct
`(dev, ino, size, mtime_secs, mtime_nanos, digest)`. On lookup, `stat`
the path and reuse the digest only if all fields match. Return
`live_cache` (or the merged map) from `update_cache` instead of
`new_digests` (`src/hld.rs:134`, `148`), which also removes the
`new_digests.clone()` at `src/hld.rs:134`. Enlarge the `BufReader` /
`BufWriter` at `src/hld.rs:107` / `141` (currently default-sized) to
256 KiB.

**Why it helps.** Today the cache trusts a path forever: a file rewritten
in place at the same path keeps its old digest (`src/hld.rs:127-129`),
so `hld` can hardlink a changed file to an unrelated one — a correctness
bug that also *looks* fast. Validation costs one `stat` per cache hit
(cheap, and already needed for suggestion 3's single metadata scan)
instead of a full re-read. The clone removal is minor but free.

**Risks / correctness traps.** This is a cache-format change: old cache
files must be detected (bincode `1.2` at `Cargo.toml:22` has no version
tag) and treated as empty, or the program will mis-decode. `mtime`
granularity matters — use `MetadataExt::mtime()`/`mtime_nsec()` (the
crate already imports `MetadataExt` at `src/hld.rs:12`), not
`SystemTime` rounding. Renamed files keep their inode, so inode alone
is not enough; size+mtime alone can false-hit on a same-size rewrite
within the same timestamp tick — accept that residual risk explicitly or
hash on any doubt. Existing tests only cover warm-cache hits
(`tests/tests.rs:180-240`); add a "mutate file, cache must re-hash" test.

**How to measure.** Fixture: warm the cache, rewrite one cached file with
different same-size content, run again: before the change, the digest is
reused (wrong); after, it is re-hashed. Speed check: warm-cache run over
10,000 cached files should stay `stat`-bound, not read-bound — compare
`time` and `debug: computing digest` counts (should be 0).

### 6. `opt-level = 3` vs `"z"`; verify BLAKE3 SIMD dispatch

**What to change.** Change `Cargo.toml:45` from `opt-level = "z"` to
`opt-level = 3`, keeping `lto = true` and `codegen-units = 1`
(`Cargo.toml:46-47`). Test, on the target machine only, whether
`RUSTFLAGS="-C target-cpu=native"` changes anything.

**Why it helps (maybe).** `"z"` trades instruction-cache footprint for
throughput: less unrolling, fewer vectorised loops. For a hash-bound
workload that may be the wrong trade, and `lto` + `codegen-units = 1`
already pays the compile-time cost that usually justifies `"z"`. Binary
size is a stated goal (`README.md:186-189`), so this is a deliberate
trade, not an oversight.

**Risks / unverified.** Whether BLAKE3 1.8.7 (locked as `1.8.7` in
`Cargo.lock`) dispatches to AVX2/AVX-512/NEON at runtime or needs
compile-time target features **cannot be verified from this repo** —
`Cargo.toml:31` enables only the `serde` feature and there is no
`target-cpu` setting anywhere. Do not assume `target-cpu=native` helps,
and do not ship it (it breaks portability of the binary). `panic =
"abort"` (`Cargo.toml:48`) is fine for a CLI and is not a performance
issue either way.

**How to measure.** Build both profiles, run the suggestion-4 fixture
(hash-bound, warm cache so IO is not the variable), `hyperfine -N`
(num runs), and record binary size (`ls -l target/release/hld`). Keep
`"z"` if the difference is within noise.

### 7. Parallelise the metadata scan; one `stat` per destination

**What to change.** Make the scan at `src/hld.rs:50-56` a `par_iter`
collecting `(path, Metadata)` (or the extracted `(len, dev, ino)`), then
filter/bucket sequentially. In `file_hardlinks`, reuse the metadata
already fetched by `inos()` (`src/hld.rs:174`) for the
`dest_metadata` fetch at `src/hld.rs:182` — change `inos` to return the
`Metadata` (or `(ino, Metadata)`) instead of discarding it
(`src/hld.rs:238-240`).

**Why it helps.** `stat` latency on a network or spinning filesystem
serialises the current loop; parallel `stat` is embarrassingly parallel.
The duplicate destination `stat` is pure waste on every deduplicated
file, in the linking phase that runs after all hashing.

**Risks / correctness traps.** `fs::metadata` follows symlinks while
`glob_to_files` used `symlink_metadata` (`src/hld.rs:220`) — preserve
that distinction; do not "optimise" one into the other. Parallelising
the scan changes error ordering (first error reported may differ); the
`unreadable_file` test (`tests/tests.rs:101-123`) expects a specific
error, so check it still passes.

**How to measure.** Fixture: 20,000 tiny files on the slowest filesystem
available (or with `strace -c` counting `statx`/`newfstatat` calls).
Before: ~3 stats per deduplicated destination + 1 per scanned file.
After: ~1 per destination. Time with `hyperfine`, `-j1` vs default.

### 8. Parallelise glob traversal within a glob

**What to change.** Either replace the `glob` crate walk
(`src/hld.rs:218-227`) with a parallel directory walk (e.g. `walkdir`
with a thread pool, or the `ignore` crate) that still honours the
`glob` pattern semantics, or split a single `**` glob into per-top-level
-subdirectory globs before the existing `par_iter` (`src/hld.rs:214`).
Dedup the glob strings themselves first (today dedup happens only on
expanded paths at `src/hld.rs:232-233`, after every overlapping glob has
already walked the same tree).

**Why it helps.** With `-r`, `src/main.rs:40-44` creates one glob per
directory, so `par_iter` over globs runs one thread for the entire
traversal — the rest of the pool sits idle until hashing starts. On a
large tree, directory walking + `symlink_metadata` per entry
(`src/hld.rs:220-224`) can dominate for many-small-files workloads.

**Risks / correctness traps.** The `glob` crate's semantics
(`**`, `?`, `[...]`, `require_literal_separator` defaults, hidden files)
are user-visible and tested (`tests/tests.rs:29-38`, `recursive` at
`tests/tests.rs:269-292`). A replacement walk must match them, including
error handling for unreadable directories (currently `path?` at
`src/hld.rs:219` propagates). Keep the final `par_sort` + `dedup`
(`src/hld.rs:232-233`) — they are also what makes overlapping globs
safe.

**How to measure.** Fixture: 10,000 files in 200 nested directories,
single `-r` invocation, no duplicates (so hashing is minimal and the
walk is isolated). `hyperfine -j1` vs default before/after; also time
`find dir -type f | wc -l` as a rough walk baseline. If the walk is a
small fraction of total time, drop this.

### 9. Faster hash maps; stop cloning in the cache prune

**What to change.** Use a fast hasher (e.g. `foldhash` or `FxHashMap`)
for the `(u64, u64)` inode map (suggestion 2) and the `Hash -> Vec`
grouping map (`src/hld.rs:79-84`), which uses the default SipHash over
32-byte keys. In `update_cache`, replace the
`collect::<Vec>().par_iter().cloned().filter(...).collect()`
(`src/hld.rs:113-120`) with a single parallel consume of the map (or a
sequential `retain`-style filter if `path.exists()` proves to be the
cost), and remove the `new_digests.clone()` at `src/hld.rs:134`
(subsumed by suggestion 5).

**Why it helps.** Hashing is `O(n)` with a large constant; for many tiny
files, map operations and `PathBuf` clones become visible. This is a
micro-optimisation — rank it last for a reason.

**Risks / correctness traps.** Do not change iteration order assumptions:
`res.into_iter()` at `src/hld.rs:86` already yields groups in arbitrary
order, so a different hasher changes only which group is processed first,
which is already nondeterministic. A wrong hasher (non-deterministic
seeding) is fine here — these maps are not persisted; only the cache
(`bincode` at `src/hld.rs:141`) is, and its key type is `PathBuf`.

**How to measure.** Only after suggestions 1–3, with a profile showing
`HashMap` time. Fixture: 20,000 tiny files, warm cache, `perf record`
(or `cargo flamegraph` if available). Expect this to be noise until the
bigger items land.

### 10. Hold the cache lock only for read/write; write atomically

**What to change.** Restructure `update_cache` so the exclusive lock
(`src/hld.rs:98-99`) covers only deserialising the cache and writing it
back (`src/hld.rs:103-111`, `136-145`), not the hashing phase
(`src/hld.rs:124-132`). Write the new cache to a temp file in the same
directory and `rename` it over `config.cache_path`, instead of
`File::create` truncating it in place (`src/hld.rs:140-141`).

**Why it helps.** Today a second concurrent `hld` blocks for the entire
hashing phase, not just the cache IO. And a crash mid-write leaves a
truncated cache that `unwrap_or_default()` (`src/hld.rs:107`) then
silently turns into a full re-hash.

**Risks / correctness traps.** Two processes hashing and then writing
concurrently need a re-read / merge under the lock, or last-writer-wins
loses the other's entries (a speed regression, not corruption). The
`.lock` file is created with `File::create` (`src/hld.rs:98`), which
truncates it — harmless for `fs2` locking, but keep the same lock path
(`with_extension("lock")`, `src/hld.rs:97`). Temp-file naming must be
unique per process to avoid two writers clobbering one temp file.

**How to measure.** Two simultaneous `hld` runs against the same cache
path: before, the second waits for the first's hashing; after, both
hash concurrently and only serialise on the write. Crash test: kill
`-9` during a cache write and confirm the old cache survives.

## Quick wins vs structural changes

**Quick wins (low effort, low risk, do first):**

- Suggestion 7 (reuse one `stat` per destination; parallelise the metadata
  scan) and suggestion 9's clone removals (`src/hld.rs:134`,
  `src/hld.rs:113-120`).
- Suggestion 4's buffer change only (`src/hld.rs:25`) — one function,
  no API change.
- Suggestion 6's trial build (`opt-level = 3`) — one line, measured
  before/after, revert if noise.
- Guarding `update_cache` when `caches.is_empty()` (part of suggestion 3)
  — removes lock file + cache load on every no-`--cache` run.

**Structural changes (do with profiling, in this order):**

- Suggestion 2 (inode pre-dedup) then suggestion 1 (size grouping) —
  together they remove most redundant reads and the mutex.
- Suggestion 3 (single unified pass) — subsumes 1, 2, and 5, but needs
  careful preservation of cache-warming and cache-first ordering.
- Suggestion 5 (validated cache format) — a format change; do it inside
  the unified pass so validation reuses the one metadata scan.
- Suggestion 8 (parallel walk) and suggestion 10 (lock scope) — only if
  profiling shows traversal or concurrency actually costs time.

## What NOT to do / false optimizations

- **Do not add intra-file BLAKE3 parallelism before measuring.** The
  per-file `par_iter` (`src/hld.rs:59`) already parallelises across
  files; splitting one file adds tree-combination complexity and a
  silent-wrong-digest risk for a workload (single huge file) that may
  not be the real bottleneck. Buffer size first (suggestion 4).
- **Do not switch hash functions.** BLAKE3 is already fast and SIMD-capable
  (dispatch unverified, suggestion 6); a weaker/faster hash trades
  collision safety for little, and every cached digest would be invalidated.
- **Do not `mmap` everything.** For small files, `mmap` page faults cost
  more than a `read`; threshold it or skip it.
- **Do not cache by path only and call it a fix.** Adding an `mtime`
  check without `size`/`ino` (suggestion 5) still false-hits on
  same-size rewrites; adding all three without a format version still
  mis-decodes old caches.
- **Do not parallelise `file_hardlinks` blindly.** Link/unlink syscalls
  are cheap and the loop is sequential (`src/hld.rs:174-196`) for a
  reason: all destinations link to one source, and `restore_file_attributes`
  (`src/hld.rs:204-209`) mutates the destination. Parallelising risks
  surprising FS behaviour for negligible gain.
- **Do not chase `par_sort`/`dedup` (`src/hld.rs:232-233`) or the
  `VecDeque` (`src/hld.rs:216`) before the walk itself.** They are
  `O(n log n)` over already-collected paths; the walk and its per-entry
  `stat` dominate.
- **Do not set `target-cpu=native` in the shipped build.** It makes the
  binary unportable; test it locally only.
- **Do not "optimise" `debug!` logging** (`src/hld.rs:23`) — `log`
  macros check the level before formatting, so at `info` (the default,
  `src/cli.rs:55-57`) they cost a branch. Only `trace!` at
  `src/main.rs:48-49` dumps all paths, and only when trace is enabled.

## Open questions / unknowns needing profiling

- **Where does time actually go?** No profile exists. Run
  `perf record --call-graph dwarf ./target/release/hld -r <fixture>` (or
  a flamegraph) on: (a) many tiny files, (b) few large files, (c) warm
  cache, (d) cold cache. Every impact rating above is conditional on
  this answer.
- **Is `io::copy`'s buffer the real limit, or is the disk/page cache?**
  Suggestion 4's cold-vs-warm experiment decides this; if cold == warm,
  drop the buffer change and look at metadata/glob instead.
- **Does `opt-level = "z"` actually cost hashing throughput, and does
  BLAKE3 1.8.7 dispatch to SIMD at runtime?** Unverifiable from this
  repo (no `rust-src`, no `target-cpu` setting, `Cargo.toml:31` only
  enables `serde`). Check the locked crate's source or build with
  `RUSTFLAGS="-C target-cpu=native"` locally and compare.
- **How large is the cache in practice, and how often is it rewritten?**
  `update_cache` rewrites the whole cache whenever any entry changes
  (`src/hld.rs:136-145`); with thousands of entries and frequent runs
  this may matter more than the hash. No data in the repo.
- **What fraction of real runs use `--cache`?** If most runs have no
  cache globs, the empty-`caches` guard (suggestion 3) matters more than
  cache-format work; if most runs warm a large cache, suggestion 5
  matters more.
- **Is the `glob` crate's `**` walk doing redundant directory visits?**
  Not verified from the repo; suggestion 8's isolated-walk measurement
  (many files, no duplicates) would tell whether replacing it is worth
  the semantics risk.
- **Does the `Mutex<HashMap>` actually contend?** It is plausible for
  many small files, but the lock is held only for a map lookup/insert
  (`src/hld.rs:62`, `71`), so hashing dominates each task. Suggestion 2
  is still correct (it also fixes the duplicate-hash race), but its
  speedup may be small — measure before claiming it.
