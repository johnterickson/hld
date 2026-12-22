# hld performance review — gufo/inkling-2-mini, 2026-12-20

Independent review of the Rust repo at `/home/john/hld` (hld: Hard Link
Deduplicator), focused on speed. Evidence is from reading `src/*.rs`,
`Cargo.toml`, `README.md`, and `tests/`, plus a few measured runs (build,
tests, and fixtures) described below. I did not read or modify anything
under `perf-review/`. All absolute numbers below are **measured on this
machine, on page-cache-warm fixtures** and are **not reproducible on cold
disk** — see "Open questions".

## What I ran (verified, not assumed)

- `cargo build --release` — finished, one harmless manifest warning
  (`package.homepage` redundant). Binary at `target/release/hld`.
- `cargo test --release` — **21/21 pass** (12 integration tests in
  `tests/tests.rs` + 9 in `tests/tests_cli.rs`).
- Fixture runs (scratch copy under the repo, deleted afterwards; numbers
  below are wall-clock from that fixture, 32-core host):
  - `hld -r -C … work` on ~213MB / 280 files (40 unique work + 50 unique
    stable 2MB files, ~60% duplicate): ~0.014s cold, ~0.004s warm.
  - `hld -r -C … big` on 3000 × 4KB random files: ~0.014–0.032s.
  - `hld --dry-run …` on an already-deduped fixture (nothing to do): ~0.007s.
  - Dry-run with `--cache` on 3000 files: ~0.014s; cache is **not written**
    in dry-run mode, but the cache dir and lock file **are created**
    (`.scratch/…/digests.lock` observed).
  - `strace -f -c` on a 3000-file dry-run (`--dry-run -r --cache …`):
    6109 `statx` (≈2/file), 3116 `openat` (≈1/file), 6018 `read` (≈2/file),
    3113 `close`, 540 `futex` (strace-inflated), 2260 `sched_yield`.

Every number here is small because the fixtures were trivially fast on this
host (page cache + 32 cores). These are *order-of-magnitude* facts about
which phases exist, not benchmarks of a real-world tree.

## Hot path — where time actually goes

The pipeline in `main.rs:42-46` is:

```
glob_to_files (files) ──┐
glob_to_files (caches)  ┴→ hardlink_deduplicate
    │                              └→ find_file_duplicates
    │                                   ├→ update_cache (lock + read + prune + hash-missing)
    │                                   ├→ serial fs::metadata loop (one stat per path)
    │                                   ├→ par_iter: ino_map lookup → cache hit or file_digest
    │                                   └→ hashmap merge, filter, collect
    └→ glob_to_files (each pattern = one glob + one stat per match, collect, par_sort, dedup)
```

1. **I/O + hashing dominate** — `file_digest` (`src/hld.rs:21-27`) opens
   each unique file, `io::copy`s into a blake3 `Hasher`. Everything else is
   metadata, locking, and allocation overhead around that.
2. **Globbing + metadata syscalls** — every file is statted at least twice
   (`glob_to_files`: `symlink_metadata` per match, `src/hld.rs:219-223`;
   then `fs::metadata` per path in the serial loop, `src/hld.rs:50-56`).
   Measured as ~2 `statx` per file with the default build.
3. **Serial phases** — `src/hld.rs:50-56` (serial metadata loop), the
   serial merge at `src/hld.rs:79-89`, and the sequential
   `file_hardlinks` loop (`src/hld.rs:156-159`).
4. **Cache machinery** — runs on every invocation even with no `--cache`
   (`src/hld.rs:47` → `update_cache` at `src/hld.rs:92`): creates the cache
   dir, truncates/creates a lock file, flocks it, reads the cache, and
   **stats every cached entry** (`path.exists()`, `src/hld.rs:118`) — all
   even when the run has zero cache globs.
5. **The dedup-then-link phase** — per group: one `fs::metadata` for the
   kept file (`src/hld.rs:171`), then per hardlink **two** stat-like calls
   (`inos()` at `src/hld.rs:174` → `fs::metadata` at `src/hld.rs:240`, plus
   `fs::metadata` again at `src/hld.rs:182`).

What is *not* on the critical path: the final `pretty_bytes`/`info!` output,
and CLI/clap parsing (negligible). blake3 itself is already parallel via
`par_iter()` on the digest map (`src/hld.rs:59-76`), so the ordering of
hashing across cores is fine.

## Ranked suggestions

| # | Suggestion | Evidence (file:line) | Expected impact | Effort | Risk |
|---|-----------|----------------------|------------------|--------|------|
| 1 | Skip cache machinery entirely when `--cache` is empty; make `update_cache` a no-op returning an empty map for zero cache paths | `src/hld.rs:47`, `src/hld.rs:92-98`, `src/hld.rs:113-119` | Removes O(cache size) statx + lock + dir-create per run with no cache use; smallest win, near-free | Trivial | Low (must keep behavior for `--dry-run`/cache tests) |
| 2 | Release profile: `opt-level = "z"` → `"3"` (keep `lto`, `codegen-units = 1`, `panic = "abort"`) | `Cargo.toml:45-48` | Hot loops (blake3 driver, hashmap ops) get much faster; binary grows | Trivial | Low; confirm binary size acceptable (`strip` stays) |
| 3 | `ino_map` `Mutex<HashMap>` (locked twice per path) → single metadata pass, group by (dev,ino), digest unique inodes only, no lock | `src/hld.rs:46`, `src/hld.rs:50-56`, `src/hld.rs:59-76` | Removes 2 lock acquisitions/path and the unbounded map; scales to small-file trees | Moderate | Medium; must keep per-path results identical |
| 4 | Reuse the glob-time `symlink_metadata` instead of re-`fs::metadata`-ing per path | `src/hld.rs:219-223` vs `src/hld.rs:50-56` | One statx per file saved (~2 → ~1); measured 2/file | Moderate (threading metadata through `glob_to_files`) | Low-medium; empty-file filter must stay |
| 5 | `update_cache`: prune with in-place `retain(|(p,_)| p.exists())` instead of `collect::<Vec>().par_iter().cloned().filter(..)` | `src/hld.rs:113-119` | Avoids ~2× PathBuf clones per cached entry; simpler code | Trivial | Low |
| 6 | `live_cache.extend(new_digests.clone())` → extend without the `.clone()` (mutate `live_cache` in place or compute directly) | `src/hld.rs:134` | O(cache) avoided memcpy per run | Trivial | Trivial |
| 7 | Cache value keyed by path → keyed/validated by (path + mtime + size[, ino]); re-hash or treat as stale on mismatch | `src/hld.rs:113-119`, `src/hld.rs:124-131` | Correctness: stale digest silently groups wrong files (e.g. edited file reports "saved"); unlocks safe stale-cache detection | Moderate | Medium (schema change; cache invalidation semantics) |
| 8 | `file_hardlinks`: drop the duplicate `inos()` + second `fs::metadata` per hardlink; compute `dest_metadata` only inside the `!dry_run` branch | `src/hld.rs:171`, `src/hld.rs:174`, `src/hld.rs:182`, `src/hld.rs:183-190` | 1–2 statx/hardlink saved (dry-run: entirely avoidable) | Trivial | Trivial |
| 9 | Write cache atomically (`tmp` + `rename`) and only when `updated`; skip `File::create`+`flock` in dry-run | `src/hld.rs:96-98`, `src/hld.rs:137-143` | Robustness (no half-written cache); slight win in dry-run | Trivial | Low (fs behavior on error must stay safe) |
| 10 | `glob_to_files`: `VecDeque` → `Vec`; skip the `.flatten().cloned()` re-wrap | `src/hld.rs:213-235` | Small allocation churn | Trivial | Trivial |
| 11 | Parallelize the `hardlink_deduplicate` group loop (or at least the metadata/count loop) | `src/hld.rs:156-159` | Helps many small groups; the links themselves are I/O-bound | Moderate | Low-medium; dry-run/ordering semantics must be preserved |

Suggestions 1–6, 8–10 are cheap, safe, and measureable. Suggestion 2 is the
single biggest lever for CPU-bound runtime but needs a real end-to-end
benchmark to quantify. Suggestion 3 is the highest-value structural
change for large small-file trees. Suggestion 7 is a correctness/robustness
fix that also makes the cache honest about stale entries; it is not a
direct speedup.

**Correctness / maintainability traps that affect speed reporting** (flagged,
not fixed):

- `file_hardlinks` returns `metadata.len() * hardlinks.len() as u64`
  unconditionally (`src/hld.rs:201`), even when every hardlink was already
  linked (the no-op path). Observed: re-running on an already-deduplicated
  fixture reports the identical "202.14 MB saved" as the first run. So
  "saved" numbers are untrustworthy on re-runs and in dry-run.
- Overlapping `--cache` and files globs double-count every file as a
  duplicate of itself (`src/hld.rs:51` → `chain(caches, paths)` +
  `src/hld.rs:79-88`). Demonstrated: `--cache 'big/**/*' big` reports
  "12.29 MB saved in the deduplication of 3000 files" for 3000 unique
  files. Deduplicate the union first.
- `ino_map` grows unboundedly (`src/hld.rs:46`) — one (dev,ino) entry per
  unique file, held for the whole run. Trivial for thousands of files,
  not for millions.

## Suggestion expansions

### 1. Skip cache machinery when `--cache` is empty

Change `hardlink_deduplicate` (`src/hld.rs:152-153`) / `find_file_duplicates`
(`src/hld.rs:47`) so that when `caches` is empty, `update_cache` is never
called (or returns an empty map early). Today, every invocation pays:
`create_dir_all` on the cache dir (`src/hld.rs:95`), `File::create` +
`lock_exclusive` on the `.lock` file (`src/hld.rs:96-98`), and a
`par_iter().cloned().filter(|(p,_)| p.exists())` over **every entry in the
cache file** (`src/hld.rs:113-119`) — including the case where the cache
file contains 10k+ entries from unrelated runs.

Why it helps: the common case (`hld -r dir`, no cache) never needs any of
this. Each cached entry costs one `statx` per run.

Risks: `update_cache` also does the empty-file filter via the caller (no);
keep `clear_cache` semantics for the non-empty case. Straightforward to
verify with `cargo test --release`.

How to measure: add a 10k-entry cache fixture and time
`hld --dry-run -r <dir> -C <big-cache>` before/after (watch `statx` in
`strace -f -c` and wall time).

### 2. Release profile: `opt-level = "z"` → `"3"`

Change `[profile.release]` in `Cargo.toml:43-48` from `opt-level = "z"` to
`opt-level = "3"` (or `"2"` if size is a hard constraint). Keep
`lto = true`, `codegen-units = 1`, `strip = "symbols"`, and
`panic = "abort"`.

Why it helps: the tool is a throughput tool; blake3's hot loop, the bincode
cache, and the hashmap merge are all CPU-bound. `z` trades size for speed;
`3` gives the compiler full freedom to specialize, unroll, and inline.

Risks: larger binary (mitigated by `strip`); longer build time (already
accepted by `codegen-units = 1`). `panic = "abort"` interacts with rayon:
a panic in any worker aborts the process — keep the current behavior but
be aware it is unchanged.

How to measure: rebuild and re-run the fixture timings in "What I ran";
compare wall time on a 3000-file / ~100MB fixture. Do **not** trust a
single run (see "Open questions").

### 3. Replace the locked `ino_map` with a metadata pass

Restructure `find_file_duplicates` (`src/hld.rs:50-76`):

1. Single serial pass (or a `par_iter`) to stat every path, keep
   `(path, len, dev, ino)`.
2. Group paths by `(dev, ino)`; each unique inode gets **one** digest;
   paths sharing an inode share the digest (identical semantics to the
   current `ino_map`, but lock-free).
3. Scan the (tiny) unique-inode set with `par_iter()` to compute digests
   (cache first, else `file_digest`).
4. Spread digests back to paths in O(N).

Why it helps: the current code does `ino_map.lock().unwrap()` **twice** per
path (`src/hld.rs:62` and `src/hld.rs:71`), under a mutex shared by all
cores, and grows an unbounded `HashMap` (`src/hld.rs:46`). For small files
(the common case — thousands of files) the map is a lock-acquisition
even where hashing is nothing.

Risks: must preserve identical grouping and the `cache.get` short-circuit
(`src/hld.rs:66-70`); must not hash a path twice. Empty-file filter stays.
Re-run `cargo test --release` plus the bogus-count reproductions above.

How to measure: fixture with 5000 × 4KB files; compare wall time and
`futex` calls (strace) before/after.

### 4. Reuse glob-time `stat` instead of re-stat-ing per path

`glob_to_files` (`src/hld.rs:219-223`) already calls `symlink_metadata()`
on every matched file — that's the same syscall the serial loop at
`src/hld.rs:50-56` then repeats with `fs::metadata` (measured: 6109
statx ≈ 2/file for 3000 files). Carry the `(dev, ino, len)` tuple out of
the glob into the digest pass (e.g. have `glob_to_files` return
`Vec<(PathBuf, Metadata)>` or at least `Vec<(PathBuf, u64 /* len */)>`).

Why it helps: one syscall saved per file, exactly 1 of the 2 statx/file I
measured.

Risks: the glob uses `symlink_metadata` (does not follow symlinks) while
the metadata loop uses `fs::metadata` (follows). Symlinked paths are
excluded by the glob already (`src/hld.rs:219-223`), so semantics must be
reconciled carefully — the excluding behavior is arguably intentional
(symlinks produce duplicate-content links) but changing it would change
behavior. Keep exclusion, carry the tuple through.

### 5. In-place cache pruning

Replace `cache.into_iter().collect::<Vec<_>>().par_iter().cloned().filter(|(p,_)| p.exists()).collect()`
(`src/hld.rs:113-119`) with `cache.retain(|(p,_)| p.exists())`. The current
version clones every cached path twice per run (into the `Vec`, then into
the filtered result), and the `par_iter` on clones buys little.

Why it helps: allocations only; cache stays identical. Modest for small
caches, meaningful for 10k+.

Risks: none (single-threaded but O(N)); can be kept parallel via a
`Vec::retain_mut`+`par_iter`-collect hybrid if desired.

### 6. Drop the `.clone()` in `live_cache.extend(new_digests.clone())`

`src/hld.rs:134` — `new_digests` is a `HashMap<PathBuf, Hash>` owned by the
closure/stack; it is cloned to feed `extend`, then dropped. Pass it by
value: `live_cache.extend(new_digests)`, or better, compute the new digests
into `live_cache`'s own entries directly.

Why it helps: removes a full copy of the cache each run.

Risks: none (`new_digests` is also returned from `update_cache` at
`src/hld.rs:148` — pass a borrowed view or keep a single copy and adapt
the caller).

### 7. Validate cache entries against (mtime, size)

Today the cache value is a bare BLAKE3 `Hash`, keyed by path
(`src/hld.rs:103-108`), and stale entries are never detected:

- a cached file that *changed* keeps its old digest → wrong grouping,
  wrong "saved" totals;
- `path.exists()` (`src/hld.rs:118`) only detects deletion, so renamed
  or replaced files are invisible.

Change the cache value to `(Hash, mtime, size)` (or `(Hash, ModifiedAt,
Size)`): on read, re-`fs::metadata` the path and compare; mismatch → re-hash.
On write, store fresh metadata. Note the README (`README.md:62`) already
documents the precondition that cached files must not change, but the tool
says nothing about what happens if they do — and currently the answer is
"silently wrong".

Why it helps: correctness/honesty of "saved" numbers; the metadata pass
already exists on the read path, so the extra cost is one `Metadata::len()`
+ `mtime()` lookup per entry, not an extra syscall.

Risks: schema change (old cache files fail to deserialize — handled by
`unwrap_or_default()` at `src/hld.rs:107`, safe); `mtime` comparisons must
tolerate sub-second truncation; size alone is a weaker check than
(mtime+size) but much cheaper. Do this *with* suggestion 5 (prune in
place) since both touch the same pass.

### 8. Slim down `file_hardlinks`

`src/hld.rs:170-201`:
- `fs::metadata(path)` once (`:171`) — used for `inode` and the return
  value, keep.
- `inos(hardlink)` (`:174`) does its own `fs::metadata` — and `:182` calls
  `fs::metadata` **again** for `dest_metadata`. Pass the metadata through
  instead of re-stat-ing.
- In dry-run mode, `dest_metadata` is computed at `:182` but only consumed
  at `:190` inside `if !config.dry_run` — skip the stat entirely in dry-run.
- Return `metadata.len() * hardlinks.len()` **only** for hardlinks that
  are actually linked (count new savings honestly).

Why it helps: 1-2 statx/hardlink, plus honest accounting.

Risks: dry-run semantics unchanged (`restore_file_attributes` still skipped);
the counting change will change reported totals (likely to the *correct*
value — flag it).

### 9. Dry-run / cache-hygiene side effects

`update_cache` unconditionally creates the cache dir and lock file even in
`--dry-run` (`src/hld.rs:94-99`) — observed `.scratch/…/digests.lock` being
created in dry-run. In dry-run the cache is never written
(`src/hld.rs:139`), so the lock/dir-create is pure side effect. Skip
`create_dir_all`/`File::create`/`flock` when `config.dry_run` is set
(still read the existing cache for the digest short-circuit — that part
is harmless).

Why it helps: removes lock/FS side effects from dry-run; trivial.

Risks: extremely low; keep the lock when actually caching (`fs2` flock
protects concurrent invocations).

### 10. `glob_to_files` allocation churn

`src/hld.rs:213-235`: `VecDeque` → `Vec` (single-ended append), flatten
with `.extend()` or a `Vec::from_iter` instead of `res.iter().flatten().cloned().collect()`,
then keep the sort+dedup (`src/hld.rs:232-233`).

Why it helps: small allocation win; no behavior change (sort/dedup must
stay for stability).

Risks: none.

### 11 (structural, deferred). Parallelize the group-link phase

`src/hld.rs:156-159` is sequential over dup groups; each group does
`remove_file` + `hard_link`/`symlink`/`reflink` + `restore_file_attributes`.
For tens of thousands of small groups this is serial-I/O-bound. A
`par_iter` over groups (or over hardlinks) is the obvious fix, but the
links are cheap relative to hashing — **do not** expect a big win.

Why it helps: modest on many-group trees; riskier than it looks (ordering,
dry-run semantics). Defer until profile data says the link phase matters.

## Quick wins vs structural changes

**Quick wins (trivial, low risk):** 1, 2, 5, 6, 8, 9, 10.
All are one-to-few-line edits in `src/hld.rs` (+ `Cargo.toml`) with
`cargo test --release` as the gate. Together they remove the serial
per-run cache machinery, the duplicate metadata syscalls, and the cache
re-write churn.

**Structural changes (moderate effort, verify against both the counted
output and duplicates)**: 3, 4, 7. These change the data flow through
`find_file_duplicates` — the lock-free unique-inode-first design, the
metadata threading, and the cache schema — each touching ~50-100 lines
across `src/hld.rs`. Worth doing together, not in isolation.

**Deferred / needs profiling**: 11.

## What NOT to do / false optimizations

- **Don't switch from blake3 to anything else.** blake3 is already the
  fastest practical option (SIMD, ~2-4GB/s/core); hashing is the dominant
  cost and is already parallel via `par_iter` (`src/hld.rs:59-76`).
  Hand-rolled SIMD or a different hash would add complexity and risk for
  zero meaningful win.
- **Don't add a `rayon`-parallel `hashmap!`/merge phase.** The merge is
  O(N), serial; parallelizing it adds overhead and memory churn with no
  measured benefit (I can't verify; don't do it blindly).
- **Don't drop the `par_sort` + `dedup()` in `glob_to_files`
  (`src/hld.rs:231-234`) or replace with an unsorted `HashSet`** — dedup
  after sort is O(N log N) and cheap; the `HashSet` version gives up
  stable order and could silently change which duplicate is kept
  (`README.md:211-212` TODO).
- **Don't remove the cache file `.lock` file or flock** (`src/hld.rs:96-98`).
  It protects against two `hld` processes racing on the same cache — the
  flock is the only cross-process safety there.
- **Don't replace `opt-level = "z"` with a hand-tuned `opt-level = 2`** —
  `3` is the right default; only downgrade to `2` if binary size is a hard
  constraint.
- **Don't add `catch_unwind`/panic-abort tweaks** — `panic = "abort"` is
  already the size/safety tradeoff; loosening it for rayon would change
  behavior without fixing the actual failure mode.
- **Don't "optimize" `io::copy` into a custom buffer loop** — the default
  8KB buffer is fine for 4KB-4MB files; a 256KB user buffer saves at most
  ~1 syscall per 32KB read and is not worth it until a profile says so.
- **Do not** try to eliminate the empty-file filter (`src/hld.rs:53`) —
  it exists to avoid treating empty files as duplicates; removing it would
  change behavior.

## Open questions / unknowns needing profiling

- **Cold-disk hashing cost is unmeasured.** Every fixture here was
  page-cache-warm (everything under ~100MB, written moments before the run).
  The single biggest question — what `file_digest` actually costs on a
  cold tree (multi-GB, cold cache) — needs a fixture on real disk
  (e.g. 5GB of files, duplicates, `sync` then run).
- **File-size distribution is unknown.** All fixtures here are
  4KB–2MB; large files (>50MB) and thousands of tiny files exercise very
  different trade-offs (serial metadata loop vs. hash throughput).
- **The `Mutex<HashMap>` contention is structural, not proven.** strace
  shows 540 futex calls but strace inflates everything; a real
  `perf`/flamegraph pass hasn't been done.
- **Cache-file growth and write cost are unmeasured.** The 3000-cached
  file fixture produced a tiny cache (<128KB); 100k+ cached entries
  (bincode of `HashMap<PathBuf, Hash>`) need a real measurement.
- **`panic = "abort"` + rayon interaction** is untested — does a panicking
  worker abort the whole run? (Likely yes; unverified.)
- **Whether `opt-level = "z"` actually costs a meaningful amount** is
  unverified — the benchmark is the only way to answer it.
- **Which duplicate gets kept** (`README.md:211-212`) is documented as an
  open TODO; not a speed question but affects which files are linked.

## Appendix — environment facts

- `cargo 1.100.1`, `rustc 1.100.1` (2026-11-25), 32 cores.
- `Cargo.toml` release profile: `strip = "symbols"`, `opt-level = "z"`,
  `lto = true`, `codegen-units = 1`, `panic = "abort"` (`Cargo.toml:43-48`).
- Tests: integration (`tests/tests.rs`, 12) + CLI (`tests/tests_cli.rs`, 9)
  — all pass on `cargo test --release`.
- blake3 1.8.x, glob 0.3, rayon 1.12, fs2 0.4, bincode 1.2, itertools 0.15.
