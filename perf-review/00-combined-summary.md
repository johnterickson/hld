# Combined summary — hld speed-improvement suggestions (synthesis of 6 independent reviews)

Date: 2026-12-20. Coordinator: Glimmer (`unsloth/glimmer`), acting both as
coordinator and as a council member. Sources (immutable, read-only):
`01-qwen4-35b-initial.md`, `02-qwen3.8-flash-next-initial.md`,
`03-inkling-2-mini-initial.md`, `04-deepseek-1214-initial.md`,
`05-nemochonk-maya-m-initial.md`, `06-glimmer-initial.md` (Glimmer's own
independent review; written without reading the other five).
No source code was changed in any phase. Line numbers refer to `src/hld.rs`
unless stated otherwise. "Measured" below means a reviewer actually ran the
release binary / `strace` on this 32-core machine; most numbers are
page-cache-warm, so cold-disk/NFS behaviour is extrapolated, not proven.

## 1. Where time goes (convergent picture)

- **Cold data: reading bytes dominates.** Qwen3.8: 1 GB cold 0.16 s vs warm
  0.02 s (j32); 2.5 GB cold 0.39 s vs warm 0.05 s. Qwen4 agrees hashing is
  nearly free warm (~2 GB/s/core). Therefore the biggest lever is *not
  reading bytes that cannot be duplicates*.
- **Many small files: syscalls/metadata dominate, not BLAKE3.** Qwen3.8/Qwen4:
  ~3.5 `statx`/file (glob `symlink_metadata` :219, `fs::metadata` :52,
  link phase :171/:174/:182, with :174 and :182 the same syscall twice);
  Qwen3.8 verified the model exactly. 20k×1 KiB: wall time stops improving
  past ~8 threads while kernel CPU rises 0.06 s → 0.47 s.
- **Cache maintenance is O(cache size) every run, even with no `-c`**
  (`update_cache` unconditional at :47; deserialize + `path.exists()` prune
  :113-119 + possible full rewrite :137-142). Qwen3.8: a 500-file run
  against a 20,500-entry cache did 23,513 `statx`; +140 % wall time vs no
  cache for zero benefit.
- **Hashing is parallel and good; serial phases are the metadata loop
  (:50-56), digest merge (:79-89), and link loop (:156-159).** Globbing is
  parallel only *across* patterns, not within one `**/*` (:213-214,
  `main.rs:32-40`).

## 2. Consensus suggestions (all or most reviewers, mostly measured)

| # | Suggestion | Evidence | Impact / effort |
|---|---|---|---|
| C1 | **Size pre-filter:** hash only files whose size occurs ≥2× (group by `(dev,size)` after the stat already paid at :52). Qwen3.8 adds optional bounded-prefix stage before full hash. | :49-56, :53 only tests `len()>0`; measured 5,000/5,000 and 2,000/2,000 full hashes on duplicate-free corpora | Large on diverse-size corpora (cold 0.39→~0.05 s bound); M effort, low risk (size is necessary for duplicates) |
| C2 | **Exactly-once inode digest:** pre-group by `(dev,ino)` before hashing; remove `Mutex<HashMap>` `ino_map` (:46, :62, :71) and its check-then-hash race. | Measured: already-linked tree = 500 digests at `-j1` vs 584–693 at `-j8/-j32` (17–39 % redundant hashing) | M effort, medium risk (cache-per-path, `dup[0]` selection) |
| C3 | **Single metadata pass:** carry `(dev,ino,len,mtime)` from glob/stat into hashing and linking; merge :174/:182; reuse source metadata. | 3.5 `statx`/file measured; :174/:182 identical syscall | ~60 % fewer `statx`; M effort, medium risk (TOCTOU/staleness) |
| C4 | **`update_reader` / large-buffer hashing** instead of `io::copy` (8 KiB buffer: measured 9 reads/64 KiB, 65/512 KiB). | :25 | 8× fewer `read`s; S effort, very low risk. mmap only above a size threshold; never `update_mmap_rayon` nested in outer `par_iter` |
| C5 | **Skip cache machinery when no `-c` globs** (except explicit `--clear-cache`); prune in place (`retain`), drop `.clone()`s (:115-119, :134), larger cache buffers, atomic tmp+rename write. | :47, :92-119 | High for large warm caches on no-cache runs; S effort, low risk |
| C6 | **Fix `-c`∩`FILE` overlap + phantom "saved":** dedup candidate union once (:51 `chain`), count only links actually made (:201 unconditional). | Measured: `-c tiny tiny` = 140,913 vs 40,210 `statx`, reported "20.48 MB saved" linking nothing | S–M effort; changes user-visible output/tests |
| C7 | **Cache validation:** key/validate by `(dev,ino,size,mtime)` instead of path-only, *before* trusting digests for non-`-c` paths. | :66-70, :100-108, :118, :148; README requires cached files "guaranteed not to change" | Correctness-first; M–H effort, format migration. **Disagreement:** returning whole `live_cache` (:148) is unsafe without validation (DeepSeek, Qwen3.8, NemoChonk) — do not do it alone |
| C8 | **Skip `restore_file_attributes` for `Strategy::HardLink`** (same inode ⇒ atime/mtime/mode already preserved). | :190, :204-210; measured 500 `chmod`+500 `utimensat` for 500 links | 2 syscalls/dup; S effort, low risk (keep for SymLink/RefLink). Qwen3.8-only; also prerequisite for C7 (it mutates shared inode mtime) |
| C9 | **Unify cache + main hashing into one pass** (Glimmer's structural proposal): one metadata scan, inode-deduped hashing shared by cache-warming and candidate hashing, cache validation reusing that scan — subsumes C1/C2/C5/C7 if done carefully. | :47, :92-148, :124-132; README TODO :211 | Medium; M effort, medium risk (preserve cache-first ordering / cache-warming semantics). Alternative to doing C5 and C7 as separate patches |

## 3. Contested / unmeasured — needs an A/B before adopting

- **`opt-level = "z"` → `"3"`** (`Cargo.toml:45`): Inkling, DeepSeek,
  NemoChonk, Qwen4 rank it high; Glimmer rates it "unknown". **Qwen3.8
  measured no gain, +25 % binary.** Treat as a one-command experiment,
  not a conclusion. Glimmer also adds: verify BLAKE3 runtime SIMD
  dispatch before blaming the profile; no intra-file BLAKE3 parallelism
  before measuring (per-file `par_iter` already parallelises).
- **Parallel link phase** (:156-159): Qwen4/DeepSeek/NemoChonk propose;
  **Qwen3.8 measured real run ≈ dry run** (link syscalls did not move wall
  time) and **Glimmer advises against blind parallelisation** of
  `file_hardlinks` (shared source inode, attribute restore). Likely low
  priority; metadata-merge (C3) captures most of it.
- **`Mutex` contention per se:** Qwen4 and Glimmer both doubt lock cost
  (ns critical sections) while agreeing on the race; Qwen3.8's sys-CPU
  explosion may be thread oversubscription, not the lock. The *race*
  (C2) is real; whether contention matters is unproven — pre-grouping
  fixes both regardless.
- **Parallel glob traversal / replacing `glob`:** structurally plausible for
  one huge `**/*`, unmeasured (Qwen4: 2,000 files/500 dirs <10 ms). High
  effort, glob-semantics risk. Defer until a ≥200k-entry tree proves it.
- **Thread-count cap for syscall-bound phases** (`main.rs:25-30`): Qwen3.8
  proposes; others silent. Plausible given j32 sys-CPU blowup, untested as a fix.
- **Cache lock scope** (hashing under exclusive flock :98, :123-146): only
  Qwen4/NemoChonk flag; concurrency win, TOCTOU risk. Defer.

## 4. What NOT to do (unanimous)

Replace BLAKE3 with a non-cryptographic hash; `target-cpu=native` (blake3
runtime-dispatches SIMD); hold the inode mutex during hashing; nest
`update_mmap_rayon` inside the outer `par_iter`; treat `path.exists()` as
cache validation; drop sort/dedup in `glob_to_files` (deterministic `dup[0]`
depends on it); use README's 2017 0.47 s figure as a baseline; "fix"
cache double-hashing — `update_cache` already returns cache hits via
`new_digests` (:148, consulted at :66-70), verified by three reviewers.

## 5. Unresolved unknowns

Cold-disk and NFS/FUSE behaviour; caches ≥100k entries; rayon spin-wait
under blocking I/O; whether `dup[0]` survivor choice must stay deterministic
(README TODO); mtime granularity/inode-reuse for C7; strategy-specific link
costs (SymLink/RefLink unbenchmarked); no benchmark harness exists
(`cargo test` uses tiny `lipsum` files) — any change needs fixtures:
unique-size, duplicate-pair, already-linked, hardlink-farm, large-cache,
`-c`∩`FILE` overlap, cold via `posix_fadvise(DONTNEED)`, measured with
`/usr/bin/time` + `strace -c` + `grep -c "computing digest" -l debug`.

## 6. Suggested sequencing (pre-critique draft)

1. **Measure first:** benchmark harness + `opt-level` A/B (zero code risk).
2. **Quick wins:** C4, C5 (skip-empty + clone/retain), C8, C6, C3 metadata merge.
3. **Core restructure:** C1 (size, then prefix if data supports it) + C2
   (inode pre-grouping) as one metadata-pipeline rewrite.
4. **Cache redesign (separate, gated):** either C7 with format versioning,
   only after C8, or Glimmer's C9 unified pass (which folds C1/C2/C5/C7
   together); do not return `live_cache` unvalidated in either design.
5. **Defer:** parallel glob, parallel linking, lock-scope, thread caps —
   revisit only with profile evidence on large/cold trees.
