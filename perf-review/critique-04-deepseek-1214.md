# Critique of `00-combined-summary.md` — project-maya/deepseek-1214-maya-xs, 2026-12-20

Critique of Glimmer's synthesis (`perf-review/00-combined-summary.md`) against my
initial review (`perf-review/04-deepseek-1214-initial.md`), the other five
initial reviews, and the working tree (`src/hld.rs`, `src/main.rs`, `Cargo.toml`,
`README.md`, `tests/`). No source or existing review file was modified. I did not
run a benchmark; all measurements cited below are the reviewers' reported results,
not new measurements by me.

---

## Fidelity errors / omissions

**F1. §2's "Consensus suggestions (all or most reviewers, mostly measured)" header
over-promises.** The table contains single-reviewer items (C8 is explicitly
"Qwen3.8-only"; C9 is explicitly "Glimmer's structural proposal") and several
rows that are not consensus:
- C1 is 4/6 proposers (Qwen3.8, Qwen4, Glimmer, DeepSeek); NemoChonk and Inkling
  do not propose it (`05-nemochonk-maya-m-initial.md` ranked table; `03-inkling-2-mini-initial.md` ranked table).
- C2 is 5/6 proposers but Qwen4 explicitly dissents ("Don't optimize the
  `Mutex<HashMap>` without a profile", `01-qwen4-35b-initial.md` NOT-to-do #3).
- C4 has an explicit dissenting vote: Inkling rejects the custom buffer loop
  (`03-inkling-2-mini-initial.md` NOT-to-do: "Don't 'optimize' `io::copy` into a custom
  buffer loop"), and Qwen3.8 rejects mmap (`02-qwen3.8-flash-next-initial.md` §5.4).
- C6 is first-class only in Qwen3.8 (#6, measured) and Inkling (correctness traps);
  DeepSeek/Glimmer mention it only as secondary correctness notes, and NemoChonk/Qwen4
  omit it. It is a correctness/honesty fix, not a performance consensus.
- C5 bundles several proposals with different support: skip-empty is Inkling/Nemo/Glimmer;
  atomic tmp+rename is Glimmer/Inkling/Nemo; larger cache buffers are DeepSeek/Glimmer;
  prune/clone removal is broader. My initial review (#7) did not propose skip-empty.
  The summary presents the bundle as consensus.

The header should say "consensus + transparently flagged single-reviewer items" and
give item-level counts, not a blanket consensus label. This matters because §6's
sequencing treats several of these rows as consensus quick wins.

**F2. §2 C1 drops the cache-warming caveat from my initial #10 and from Glimmer/Qwen3.8.**
My initial review explicitly says: "still hash cache paths (`124-132`) because cache
needs digests, and hash paths whose size occurs at least twice" (`04-deepseek-1214-initial.md`,
ranked #10 / expanded §10). The summary's C1 says "hash only files whose size occurs ≥2×"
with no cache-path exception. Applied literally, a unique-size `-c` file is not hashed
and never warmed, breaking cache semantics and `tests/tests.rs:165-234`
(`deduplication_with_cache`). Glimmer #1 and Qwen3.8 §3.1 both warn that cache paths
must still be hashed even when size-unique. The summary also drops:
- Glimmer's "≥2 distinct inodes" nuance (after C2 pre-grouping; counting paths rather
  than distinct inodes can trigger hashing for already-linked pairs);
- cache-first ordering / `dup[0]` cache-path preference (`06-glimmer-initial.md` #1/#3;
  `02-qwen3.8-flash-next-initial.md` §3.1);
- the cheaper effort estimates: Qwen4 rated C1 S, Glimmer Low-medium; summary picks M
  (Qwen3.8's two-stage rating) even though it demotes the prefix stage to optional.

**F3. §2 C3 omits parallel metadata collection and symlink semantics.** My initial #3
says "Collect the combined `caches`/`paths` references first, then `par_iter` metadata"
(`04-deepseek-1214-initial.md`, expanded §3). Glimmer #7 ("Parallelise the metadata scan"),
NemoChonk #5 ("Parallelize metadata collection"), and Inkling #3 ("single serial pass
(or a `par_iter`)") also propose it. The summary's C3 only says "carry metadata" and
"merge :174/:182"; it never says the metadata scan should be parallel. That leaves a
consensus proposal homeless. My initial risk note also says `glob_to_files` uses
`symlink_metadata` (no follow; excludes symlinks) while `find_file_duplicates` uses
`fs::metadata` (follows); reusing glob metadata could change behavior. Summary C3's
risk column mentions only TOCTOU/staleness, not symlink semantics. Glimmer #7,
Qwen3.8 §3.3, and Inkling #4 all flag this distinction.

**F4. §2 C4 is presented as consensus while burying explicit dissent.** Inkling's
NOT-to-do rejects a custom buffer loop ("the default 8 KiB buffer is fine for 4KB-4MB
files; a 256KB user buffer saves at most ~1 syscall per 32KB read and is not worth it
until a profile says so", `03-inkling-2-mini-initial.md`). Qwen3.8 §5.4 says do not add
mmap/`update_rayon`/`update_mmap_rayon`; my initial #1 says optionally enable mmap/rayon
for large files, and the summary's "mmap only above a size threshold" is Qwen4/DeepSeek/
Glimmer guidance folded into a consensus cell without attribution. The summary's
"very low risk" also papers over the mmap/rayon risk flagged by Qwen4 (Low-Medium) and
my initial review (Low-Medium). A consensus row should state the dissent and gate C4
on a cold/large-file A/B.

**F5. §2 C5 conflates a bundle and overstates its measured basis.** The summary says
"Skip cache machinery when no `-c` globs ... prune in place ... drop `.clone()`s ...
larger cache buffers, atomic tmp+rename write" and rates "High for large warm caches on
no-cache runs; S effort, low risk". Problems:
- Skip-empty is not consensus (see F1), and my initial #7 did not propose it.
- The +140 % wall-time measurement is from a `-c` run, not a no-`-c` run (Qwen3.8 §1.5/
  §3.7: 20k-file corpus, warm cache, cached digests reused, 0.17–0.18 s vs 0.07–0.08 s).
  The no-`-c` cost is structurally true (`update_cache` unconditional at `:47`) but not
  quantified by that measurement; see correctness C1 below.
- "S effort, low risk" underrates the garbage-collection hole: if no-`-c` runs skip
  `update_cache` entirely, the cache is never pruned on the common invocation. Qwen3.8
  #7 rates this M/medium and says "needs a bound/TTL or prune-on-lookup-miss"; Qwen4 #9
  and NemoChonk #4 also propose bounding/eviction. The summary's §5 lists "caches ≥100k
  entries" as an unknown but assigns no owner for eviction.
- Atomic tmp+rename is robustness/crash-safety, not a speed win; it is Glimmer #10 and
  Inkling #9, not consensus. It should be separated from the speed items.

**F6. §2 C6 overstates consensus and drops preservation risks.** Only Qwen3.8 #6 and
Inkling's correctness traps treat the `-c`∩`FILE` overlap as a first-class item;
DeepSeek/Glimmer mention it as secondary, NemoChonk/Qwen4 omit it. My initial review
flagged overlap/phantom-saved as risks inside suggestions #2/#5/#8, not as a ranked
suggestion. The summary also omits:
- cache paths must remain dedup candidates ("a `-c` file may be the file we link onto",
  Qwen3.8 §6.7; `tests/tests.rs:165-234` depends on it);
- the exact test assertions that will change (`tests/tests.rs:62, 98, 310, 336` assert
  the "saved … N files" string, Qwen3.8 #6);
- phantom saved counts for already-linked groups and cross-device skips, not only the
  `-c` overlap (Qwen3.8 §1.7/§3.6; Glimmer/Inkling secondary notes; my initial #8 risk).

**F7. §2 C7's "Disagreement" note misattributes the positions.** The summary says
"returning whole `live_cache` (:148) is unsafe without validation (DeepSeek, Qwen3.8,
NemoChonk) — do not do it alone". Facts:
- Qwen3.8 is the reviewer who *proposed* returning the whole live cache, bundled with
  `(dev,ino,size,mtime)` validation keys and backed by measurements (`02-qwen3.8-flash-next-initial.md`
  #2 and §3.2: "Return `live_cache` instead").
- Glimmer #5 also proposes validating by `(dev,ino,size,mtime)` and returning the full
  live cache (`06-glimmer-initial.md` #5).
- NemoChonk never took a position on returning `live_cache`; its cache items are
  skip-when-empty (#1), clone removal (#6), and conditional validation (#8).
- DeepSeek (my initial #6/#7 risks and NOT-to-do) is the actual cautionary voice:
  "Do not change `update_cache` to return `live_cache` without fingerprint validation"
  (`04-deepseek-1214-initial.md` NOT-to-do).

The summary recasts the proposal's author as a critic and invents a NemoChonk position.
It also hides the real architectural fork (return validated live cache vs keep
`new_digests`) that §6 step 4 must resolve. C7's own wording "before trusting digests
for non-`-c` paths" only makes sense under the live-cache redesign; see correctness C5.

**F8. §2 C9 provenance and subsumption overclaimed.** C9 is Glimmer-only, yet sits in a
consensus table. Glimmer #3 says the unified pass subsumes size grouping, inode pre-dedup,
and cache validation; it does not subsume C5's atomic tmp+rename write or larger buffers
(Glimmer #10/#5 are separate). Summary C9 says C9 "subsumes C1/C2/C5/C7 if done carefully"
— overclaims C5. C9's validation also needs C8 (skip HardLink restore) as prerequisite
because restore mutates shared inode mtime; summary §6 step 4 gates C7 on C8 but not C9.

**F9. §3 opt-level camp is miscounted.** Summary says "Inkling, DeepSeek, NemoChonk,
Qwen4 rank it high". My initial #4 rated it Medium-high (a champion-ish position), and
Inkling #2 calls it the single biggest lever pending benchmark. But NemoChonk #9 rates
impact Low-medium, and Qwen4 #7 rates impact Unknown / low single-digit % and explicitly
says blake3 SIMD is unaffected. The real split is 2 champions (Inkling, DeepSeek),
2 hedgers (NemoChonk, Qwen4), 1 measured null (Qwen3.8), 1 unknown (Glimmer). The
summary's "4 vs 1" framing makes Qwen3.8's null look like lone dissent against a
majority that does not exist.

**F10. §3 parallel link phase omits Inkling and conflates C3 with link work.** Summary
says "Qwen4/DeepSeek/NemoChonk propose"; Inkling #11 also proposes parallelizing the
group-link loop, explicitly deferred ("do not expect a big win", `03-inkling-2-mini-initial.md`
#11). Summary says "metadata-merge (C3) captures most of it" — C3 removes redundant
`statx`; parallel linking spreads `unlink`/`linkat`/`utimensat`/`chmod`. C3 does not
capture the link-phase benefit. The low-priority verdict should rest on Qwen3.8's null
measurement (dry 0.05 s vs real 0.04 s, §1.6) and Glimmer's caution ("Do not parallelise
`file_hardlinks` blindly", `06-glimmer-initial.md` NOT-to-do), not on C3. Also Qwen4
ranked it #4 as a quick win (S effort), so the summary flattens a real asymmetry.

**F11. §3 Mutex attribution is wrong in several places.** Summary says "Qwen4 and Glimmer
both doubt lock cost (ns critical sections) while agreeing on the race". Qwen4 doubts
lock cost but never flags the check-then-hash race; its only race mention is the
stat→remove→link TOCTOU (`01-qwen4-35b-initial.md`, expanded #2). Glimmer doubts the
speedup but does flag the race (`06-glimmer-initial.md` hot path/#2/open question).
Inkling also doubts contention ("structural, not proven", `03-inkling-2-mini-initial.md`
open questions) and is omitted. Qwen3.8 attributed the sys-CPU explosion to the mutex
plus syscall contention (`02-qwen3.8-flash-next-initial.md` §1.4/§6.4), not to "thread
oversubscription"; the summary's oversubscription hypothesis is unattributed. And
"pre-grouping fixes both regardless" overclaims: pre-grouping fixes the race and removes
the lock, but it does not address the measured sys-CPU explosion from `statx`/`read`
volume across 32 workers (Qwen3.8 §3.9; C3 and thread-pool policy target that).

**F12. §3 thread-count cap misattributes and misstates the proposal.** Summary says
"Qwen3.8 proposes; others silent". NemoChonk #7 proposes tuning the Rayon thread count
(`05-nemochonk-maya-m-initial.md` #7, expanded §7). Qwen3.8's proposal is phase-appropriate
pools (smaller pool for metadata/glob, full pool for hashing) or a sane default, keeping
`-j` override semantics; a blanket "cap" would regress large-file runs (Qwen3.8 §3.9:
1 GB j8 0.05 s vs j32 0.02–0.04 s). Summary §6 step 5 defers thread caps "revisit only
with profile evidence on large/cold trees", but the measured sys-CPU blowup is on warm
20k×1 KiB trees — the wrong regime. Qwen4's open question #6 also notes serial phases
ignore `-j`; that is relevant and dropped.

**F13. §3 cache lock scope attribution is wrong and internally inconsistent.** Summary
says "only Qwen4/NemoChonk flag". Glimmer #10 is exactly this proposal ("Hold the cache
lock only for read/write, not hashing; write cache atomically (temp + rename)",
`06-glimmer-initial.md` #10); my initial review flags "Reducing cache lock duration
(`src/hld.rs:94-98`, `145-146`) is also structural" (`04-deepseek-1214-initial.md`,
Quick wins vs structural changes); Inkling #9 flags dry-run flock side effects
(`03-inkling-2-mini-initial.md` #9). At least four reviewers flag lock scope, not two.
The summary's C5 row imports Glimmer #10's atomic tmp+rename half while §3 drops
Glimmer's authorship of the lock-scope half and uses "only Qwen4/NemoChonk" to justify
deferral. That is internally inconsistent and weakens the deferral rationale.

**F14. §4's "What NOT to do (unanimous)" header overstates several rows.**
- `target-cpu=native` is explicit in Glimmer and Qwen4 only; Qwen3.8, Inkling, DeepSeek,
  and NemoChonk do not list it (`01-qwen4-35b-initial.md` NOT #2; `06-glimmer-initial.md`
  NOT-to-do).
- "hold the inode mutex during hashing" is explicit in NemoChonk only
  (`05-nemochonk-maya-m-initial.md` NOT-to-do); the others do not list it as a NOT item.
- "nest `update_mmap_rayon` inside the outer `par_iter`" is explicit in DeepSeek,
  Glimmer, and Qwen3.8; Qwen4/Inkling/NemoChonk do not flag it.
- "README 0.47 s as baseline" is explicit in Qwen4/Qwen3.8/DeepSeek/Glimmer/Inkling,
  not NemoChonk.
- "cache double-hashing ... verified by three reviewers" undercounts: Qwen4, DeepSeek,
  NemoChonk, Glimmer, and Qwen3.8 all verify the `new_digests`→`:66` path (Qwen3.8 §1.5
  and §3.2; Glimmer hot path; NemoChonk cache caveat; Qwen4 NOT #6; my initial hot path).
  Also Qwen3.8 and Inkling do not list the double-hash item in their NOT sections, so
  "unanimous" is false as a section-level claim.

**F15. §5 drops many of my initial open questions and other reviewers' unknowns.**
My initial open questions included actual phase distribution/profile, SIMD/AVX-512
availability and buffer-size effect, cache stale-entry rate, hardlink/restore cost,
lock contention under concurrent runs, glob replacement semantics, `Path::exists`
symlinks/permissions, and cache format migration. Summary §5 keeps some (cold-disk/NFS,
caches ≥100k, rayon spin-wait, dup[0] determinism, mtime granularity/inode reuse,
strategy link costs, no harness) but drops:
- AVX-512/hardware caveat (Qwen3.8 §6.8: 4–5 GB/s/core is AVX-512-specific; before/after
  claims need an AVX2-class control);
- phase distribution/profile (my initial; summary §1 asserts serial phases without a
  profile);
- cache stale-entry rate and lock contention under concurrent runs (my initial; Qwen4 #6);
- glob replacement semantics (my initial #5; Glimmer #8; Qwen3.8 §3.3);
- `Path::exists` symlink/permission behavior (my initial);
- panic=`abort` + rayon interaction, atime write-back/O_NOATIME, file-size distribution
  (Inkling open questions; Qwen3.8 §6.5/§6.6);
- `--parallel` semantics: serial metadata/link phases ignore `-j` (Qwen4 open #6);
- `-r` traversal scope: `require_literal_leading_dot: false` includes `.git/`,
  `node_modules/`, `~/.cache/`, and no `--exclude` exists (Qwen3.8 §6.3);
- corrupt-cache diagnostic, cache growth/eviction, `--clear-cache` no-op without `-c`,
  cache paths as candidates, error ordering, cache-first ordering, `update_cache` digest
  loop already `par_iter`, async/io_uring, empty-file filter, flock rationale, debug
  logging, strip/panic/LTO, glob allocation trim, sorted digest grouping, faster hash
  maps, `cache_path.parent().unwrap`, `File::open.ok()` swallowing errors, dry-run lock
  file creation, `-r` hidden dirs, SymLink `set_permissions` following target, dry-run
  `dest_metadata` stat, README UPX size tradeoff. Several are listed in Missing items below.

---

## Correctness errors

**C1. §1 bullet 3 conflates two different Qwen3.8 measurements.** "A 500-file run against
a 20,500-entry cache did 23,513 `statx`; +140 % wall time vs no cache for zero benefit"
attaches +140 % to the 500-file/20.5k-cache run. In Qwen3.8, 23,513 `statx` is the
500-file run against a 20,500-entry cache (`02-qwen3.8-flash-next-initial.md` §0 table/
§3.7); +140 % is a different 20k-file corpus with warm cache (0.17–0.18 s vs 0.07–0.08 s,
§1.5/§3.7), where cached digests were reused and `-c` was in play. That run also contains
the `-c`∩`FILE` overlap explosion (140,913 vs 40,210 `statx`, §1.7), not just cache
maintenance. The qualitative claim "update_cache runs even with no `-c`" is structurally
true (`src/hld.rs:47`), but the quantification is borrowed from a `-c` run and overstates
no-`-c` maintenance cost. Fix: cite the two runs separately and source the no-`-c` claim
to code/Qwen4/Nemo/Glimmer, not the +140 % number.

**C2. §1 bullet 1 conflates Qwen4's ~2 GB/s/core with Qwen3.8's 4–5 GB/s/core.**
Summary says "Qwen4 agrees hashing is nearly free warm (~2 GB/s/core)". Qwen4's ~2 GB/s/core
is an implied *wall-clock* figure inclusive of syscalls (4000×64 KiB, j1 0.11 s,
`01-qwen4-35b-initial.md` conclusion 1); Qwen3.8 measured 4–5 GB/s/core *user-time* on
an AVX-512 box (`02-qwen3.8-flash-next-initial.md` §1.2). These are different regimes and
methodologies; collapsing them hides the hardware caveat and makes §1's "biggest lever"
conclusion regime-dependent. State both figures and the AVX-512 caveat.

**C3. Preamble vs §1/C1 cold-data wording.** Preamble says "most numbers are
page-cache-warm, so cold-disk/NFS behaviour is extrapolated, not proven." But §1 bullet 1
and C1 lean on Qwen3.8's *measured* cold numbers (1 GB cold 0.16 s vs warm 0.02 s;
2.5 GB cold 0.39 s vs warm 0.05 s via `posix_fadvise(DONTNEED)` on NVMe). What is
unmeasured is device-cold/spinning-disk/NFS latency, not data-cold on NVMe. Reword so
the 0.16/0.39 figures are not implied to be extrapolated.

**C4. §1 bullet 2 line nit and overgeneralization.** Glob `symlink_metadata` call is at
`src/hld.rs:220` (`:219` is the `if path` line), not `:219`. Also "~3.5 `statx`/file" is
the dedup-flow figure (Qwen4 14,014/4,000; Qwen3.8 3,512/1,000); Inkling measured
6,109 `statx` for 3,000 files ≈2/file on a dry-run unique corpus
(`03-inkling-2-mini-initial.md` "What I ran"). The summary presents 3.5 as the convergent
picture without noting that dry-run/unique corpora are cheaper.

**C5. C7's hazard framing is inaccurate about current behavior.** "validate ... *before*
trusting digests for non-`-c` paths" implies non-`-c` paths trust the cache today. They
do not: `update_cache` returns `new_digests` (`src/hld.rs:148`) keyed only on this run's
`-c`-globbed paths, so `cache.get` (`src/hld.rs:66`) can never hit for a purely non-`-c`
path (Qwen3.8 measured 2,000/2,000 re-hashes on run 2, §3.2). The live hazard today is
stale digests for `-c` paths guarded only by `path.exists()` (`src/hld.rs:118`); the
non-`-c` hazard is created *by* the C7/C9 redesign returning `live_cache`. The summary
blurs which paths are trusted today vs post-change.

**C6. C8's "same inode ⇒ atime/mtime/mode already preserved" overstates the semantics.**
Hardlinking destination to source makes destination share *source's* inode attributes,
not destination's previous attributes. Current `restore_file_attributes` after
`fs::hard_link` (`src/hld.rs:184-190, 204-210`) sets destination path attributes on the
shared inode, mutating `dup[0]`'s mtime/mode; skipping restore avoids that mutation but
changes destination metadata if source/dest differed. The summary should state this
tradeoff and add a regression test for `dup[0]` mtime/mode. Also for `Strategy::SymLink`,
`fs::set_permissions` (`src/hld.rs:208`) follows the symlink to the target, not the
symlink itself; summary C8 says "keep for SymLink/RefLink" without that caveat
(Qwen3.8 critique; source line verified).

**C7. C9's subsumption and prerequisite claims are incomplete.** Glimmer #3 does not
include C5's atomic tmp+rename or larger buffers; summary C9 says C9 "subsumes C1/C2/C5/C7"
— overclaims C5. C9's mtime validation also needs C8; summary §6 step 4 gates C7 on C8
but not C9.

**C8. §3's "metadata-merge (C3) captures most of [parallel link]" conflates orthogonal
work.** C3 removes redundant `statx`; parallel linking spreads `unlink`/`linkat`/
`utimensat`/`chmod`. C3 does not capture link-phase benefit. The correct low-priority
basis is Qwen3.8's null measurement (real ≈ dry run, §1.6) plus Glimmer's caution
(`06-glimmer-initial.md` NOT-to-do), not C3.

**C9. §3's "pre-grouping fixes both regardless" overclaims.** Pre-grouping fixes the
check-then-hash race and removes the mutex; it does not address the measured sys-CPU
explosion (0.06→0.47 s at j32 on warm 20k×1 KiB) from `statx`/`read` volume across 32
workers. C3 and thread-pool policy target that; using C2 to wave away contention while
deferring both leaves the measured regression unowned.

**C10. C5's "S effort, low risk" underrates the GC hole and `--clear-cache` no-op.**
Skipping cache machinery on no-`-c` runs while pruning only when `-c` is present means
the common invocation never garbage-collects the cache. Qwen3.8 #7/Qwen4 #9/NemoChonk #4
rate this medium and propose a bound/TTL or prune-on-lookup-miss. Related, unflagged by
the summary: `--clear-cache` with no `-c` is a no-op today — with `clear_cache`,
`original_cache_size = 0`, `live_cache` stays empty, `updated` remains false
(`src/hld.rs:100-121, 135-142`), so the cache file is never truncated. C5's parenthetical
"except explicit `--clear-cache`" protects a behavior that does nothing; making it do
something is a behavior change NemoChonk #1 already asked to specify explicitly.

**C11. §4 "verified by three reviewers" undercounts and "unanimous" overstates.**
At least Qwen4, DeepSeek, NemoChonk, Glimmer, and Qwen3.8 verify the `new_digests`→`:66`
path; "three" is wrong. Section-level "unanimous" is false for target-cpu, hold-mutex,
nested mmap_rayon, README baseline, and double-hash (see F14).

**C12. §5 measurement recipe wording.** `strace -c` should be `strace -f -c` to capture
rayon worker syscalls (Qwen3.8 §7 uses `strace -f -c`); `grep -c "computing digest" -l debug`
conflates hld's `-l debug` flag with grep; the recipe is `hld -l debug ... | grep -c`.
Minor, but it affects reproducibility.

---

## Ranking/sequencing disagreements

The consensus/contested split is directionally right (opt-level contested, parallel link
demoted, parallel glob deferred, cache lock scope deferred, thread cap contested, mutex
race real but contention unproven), but §6's order has several problems.

**Preferred order:**

0. **Design memo: C9 unified pass vs C5+C7 incremental.** Decide this before committing
   code, alongside harness work. Summary step 4 offers Glimmer's C9 after step 3 commits
   C1+C2 and step 2 commits C5; C9 subsumes C1/C2/C5/C7 (except atomic write/lock scope),
   so if C9 is chosen, step 3's rewrite and parts of C5 are throwaway. The fork is a
   design decision, not an implementation step. Also decide `dup[0]` determinism/sorted
   digest grouping and cache format versioning here.

1. **Honest accounting + benchmark harness first.** Put C6 (dedup candidate union once,
   count only links actually made) before any before/after A/B, because the printed
   "saved" metric is inflated by self-groups and already-linked groups; Qwen3.8 §3.6
   explicitly warns benchmarks built on it are untrustworthy. Harness fixtures: unique-size,
   duplicate-pair, already-linked, hardlink-farm, large-cache, `-c`∩`FILE` overlap,
   cold via `posix_fadvise(DONTNEED)`, AVX2-class control, dry-run, corrupt cache. Record
   Qwen3.8's existing opt-level null result (933,536→1,168,920 bytes, +25 %, no gain;
   tiny j32 ~10 % at noise edge) rather than re-listing opt-level A/B as an unresolved
   first step; optionally reproduce only on a cold/AVX2 fixture.

2. **Zero-regret safety/quick wins:** C8 (HardLink restore skip — correctness fix and
   C7/C9 prerequisite; add regression test for `dup[0]` mtime/mode), C5 skip-empty early
   return (separate from prune/clones; preserve `--clear-cache` semantics and define
   dry-run lock hygiene), C4 buffer-only (`update_reader`; no mmap/rayon; contested by
   Inkling/Qwen3.8, gate on cold/large A/B), C3-lite (delete duplicate
   `fs::metadata(hardlink)` at `:182`, skip dry-run `dest_metadata` at `:182`), cache
   clone removals/buffer enlargement, corrupt-cache error at `:107`, dry-run cache hygiene,
   glob allocation trim. These are low-risk and architecture-independent. C4 should not
   be first in an unordered quick-win list; it is contested.

3. **Core metadata pipeline:** C3-full + C1 size-only + C2 inode pre-grouping as one
   rewrite. Include parallel metadata scan, symlink semantics, cache-warming caveat
   (cache paths hashed even when size-unique), cache-first ordering/`dup[0]`, and
   distinct-inode bucketing. C6 should be bundled or immediately after if not done in
   step 1. Why: C1's `(dev,size)` bucketing and C2's inode pre-grouping both consume the
   tuple C3 builds; splitting C3-lite vs C3-full avoids building the metadata plumbing
   twice. C1's size-only pre-filter is S effort and has the largest measured payoff
   (cold 0.39→~0.05 s bound), so it should not be buried under a blanket M rating.

4. **Cache redesign (C7 or C9 per step 0), gated on C8:** format versioning, corrupt-cache
   error, growth cap/eviction/TTL, cache-first ordering and cache-warming semantics,
   lock scope folded in (Glimmer/Qwen4/Nemo/DeepSeek) with TOCTOU merge protocol, and
   do not return `live_cache` unvalidated. Restore C7's measured evidence (run 2
   2,000/2,000 non-`-c` re-hashes vs 0 for `-c`-covered; Qwen3.8 §3.2) and the current
   hazard distinction (stale `-c` paths vs future non-`-c` hits). C8 is prerequisite for
   both C7 and C9; make that explicit before cache work, not buried in an unordered
   quick-win list.

5. **Defer/re-evaluate:** parallel glob (unmeasured; glob-semantics risk; need ≥200k tree),
   parallel linking (Qwen3.8 null + Glimmer caution; Inkling deferred), thread pools/
   phase-appropriate pools (measured warm small-file sys-CPU blowup; re-run j-sweep after
   step 3, not "large/cold trees"), lock scope if not folded into cache redesign, sorted
   digest grouping/faster maps after profile. Parallel glob and parallel linking are the
   only genuinely deferrable items; thread cap has existing warm-tree evidence and should
   be re-evaluated, not shelved.

**Specific sequencing disagreements with §6:**
- Step 1's opt-level A/B is redundant/misleading: Qwen3.8 already ran it; Glimmer unknown;
  record/close or reproduce only on cold/AVX2.
- Step 2's "Quick wins" includes C3 metadata merge despite §2 C3 rating M effort/medium
  risk; C6 changes user-visible output/tests; C5 skip-empty/clone/retain includes GC hole
  and atomic write; C4 is contested. C3-lite (duplicate stat merge) is quick; C3-full is
  structural and belongs with C1/C2.
- Step 3 C1+C2 rewrite and step 4 C9 alternative conflict; decide fork at step 0.
- Step 4 C9 also needs C8; summary gates only C7.
- Step 5 thread-cap deferral points at wrong regime (warm small-file evidence exists).
- C8 under-ranked in spirit: summary frames it as 2 syscalls/dup plus C7 prerequisite;
  Qwen3.8 shows restore mutates shared inode mtime/mode, the opposite of restoring
  destination attributes. It is a present-tense correctness fix and should be explicit
  before cache redesign.

---

## Missing items

1. **Parallel metadata scan** — my initial #3, Glimmer #7, NemoChonk #5, Inkling #3.
   Qwen4 #2 proposes metadata reuse, not parallel scan. Summary C3 only carries metadata;
   no proposal says parallelize the scan.
2. **Cache growth cap / eviction / TTL** — Qwen4 #9, Qwen3.8 #7 risk, NemoChonk #4.
   Summary §5 lists caches ≥100k as unknown but assigns no owner; C5 skip-empty makes
   no-`-c` runs never prune.
3. **Corrupt/incompatible cache silently degrades to empty map** —
   `bincode::deserialize_from(...).unwrap_or_default()` at `src/hld.rs:107`, and
   `File::open(...).ok()` swallows open errors (`:104-106`). Qwen3.8 #12, NemoChonk #4
   risk, Glimmer hot path. Format migration combined with silent tolerance turns C7/C9
   into a regression; S effort diagnostic belongs in step 2.
4. **Deterministic `dup[0]` via sorted `(digest,path)` grouping** — Qwen3.8 #11; summary
   §5 asks whether `dup[0]` must stay deterministic but no proposal addresses it. It
   interacts with C2/C9 ordering and reproducible benchmarks.
5. **Glob allocation trim** — `VecDeque`→`Vec`, `extend` instead of `flatten().cloned()`
   (`src/hld.rs:216,231`): my initial #9, Qwen4 #10, Qwen3.8 #10, Inkling #10,
   NemoChonk #10, Glimmer #9. Triple+ coverage, absent from summary.
6. **Dry-run cache hygiene** — `update_cache` creates cache dir and lock file even in
   dry-run (`src/hld.rs:94-99`); Inkling #9, Qwen4 #6 detail. Summary C5 skip-empty does
   not cover dry-run; also dry-run `dest_metadata` stat at `:182` (Inkling #8).
7. **`--clear-cache` no-op without `-c`** — Qwen3.8 critique C5; NemoChonk #1 asks to
   specify behavior; summary C5 parenthetical protects a no-op.
8. **Cache paths must remain dedup candidates and cache-first ordering/`dup[0]` caveat**
   — Qwen3.8 §6.7, Glimmer #1/#3, `tests/tests.rs:165-234`. Summary C9 mentions cache-first
   ordering but C1 omits it and C6 has no risk note.
9. **Symlink metadata semantics caveat** — my initial #3, Glimmer #7, Qwen3.8 §3.3,
   Inkling #4: glob `symlink_metadata` excludes symlinks while `fs::metadata` follows;
   summary C3 risk only TOCTOU/staleness.
10. **Error ordering / unreadable-file test** — my initial #3, Glimmer #7
    (`tests/tests.rs:101-123`); parallel metadata scan changes first-error ordering.
11. **`cache_path.parent().unwrap()` panic on bare filename cache path** (`src/hld.rs:94`)
    — Qwen3.8 §3.2; summary missing.
12. **`-r` traversal scope hidden dirs** — `require_literal_leading_dot: false` means
    `.git/`, `node_modules/`, `~/.cache/` are globbed/stat'd/hashed, no `--exclude`
    (`src/main.rs:33`, `glob-0.3.4/src/lib.rs:49`); Qwen3.8 §6.3. Potentially largest
    real-world waste; summary §5 lacks it.
13. **AVX-512/hardware caveat** — Qwen3.8 §6.8; summary §1 conflates 2 vs 4–5 GB/s and
    §5 lacks the AVX2 control requirement.
14. **Phase distribution/profile unknown** — my initial open questions; summary §1 asserts
    serial phases without a profile; §5 only says no harness.
15. **Cache stale-entry rate, lock contention under concurrent runs, glob replacement
    semantics, `Path::exists` symlink/permission behavior** — my initial open questions;
    Qwen4 #6; Glimmer #8; Qwen3.8 §3.3. Summary §5 drops these.
16. **`panic = "abort"` + rayon interaction, atime write-back/O_NOATIME, file-size
    distribution** — Inkling open questions; Qwen3.8 §6.5/§6.6. Summary §5 lacks.
17. **`--parallel` semantics: serial metadata/link phases ignore `-j`** — Qwen4 open #6;
    relevant to thread-cap item; summary missing.
18. **NOT-to-do guardrails lost in synthesis:** don't parallelize `update_cache`'s digest
    loop further (already `par_iter`, Qwen4 NOT #7; live footgun for C9); don't
    rayon-parallelize the O(N) digest merge (Inkling NOT; summary §1 lists merge hotspot
    but no proposal); don't add async/io_uring (Qwen4 NOT #4); empty-file filter must stay
    (Inkling NOT); don't remove flock/lock file (Inkling NOT); don't optimize `debug!`
    logging (Glimmer NOT); strip/panic/LTO not standalone runtime optimizations
    (NemoChonk NOT); don't chase `par_sort`/`dedup`/`VecDeque` before walk (Glimmer NOT);
    don't cache by path only or mtime-only (Glimmer NOT); don't mmap everything (Glimmer
    NOT). Summary §4 keeps the major ones but drops these.
19. **Opt-level README size tradeoff** — README release story prizes small UPX-able binary
    (`README.md:188-193`); Qwen3.8 measured +25 % binary; Qwen4/Glimmer/Qwen3.8 note the
    tradeoff. Summary says +25 % binary but not the size-goal context.
20. **`SymLink` `set_permissions` follows symlink to target** — `src/hld.rs:208`; summary
    C8 says keep for SymLink/RefLink without caveat (Qwen3.8 critique).
21. **Phantom saved counts for already-linked/cross-device/dry-run groups** — Qwen3.8 §1.7/§3.6,
    Glimmer/Inkling secondary, my initial #8 risk. Summary C6 mentions unconditional `:201`
    but not these cases explicitly.
22. **`update_cache` digest loop already `par_iter`** and **`tests/tests.rs:201-230` warm
    cache no-second-digest assertion** — summary §4 says verified by three reviewers but
    drops the test citation and the "don't parallelize further" guardrail.
23. **Qwen4 I-vs-J cache measurement** (2000×64 KiB, cache-hit 0.01–0.02 s vs rehash
    0.02 s, "cache hit saved almost nothing") — Qwen4 conclusion 5; summary only cites
    Qwen3.8's +140 % and drops this direct small-file cache-value measurement.
24. **Inkling measurements omitted:** 6,109 `statx` ≈2/file on 3,000-file dry run;
    540 futex / 2,260 sched_yield; ~0.014 s cold / ~0.004 s warm on 213 MB/280 files;
    2 reads per 1 KiB file; dry-run lock file created. Summary §1/§3/§5 drops these.

---

## What the summary got right

- **§1 convergent picture:** cold data reading bytes dominates; many-small-files
  workloads are syscall/metadata-bound rather than BLAKE3-bound; cache maintenance is
  O(cache size) every run structurally (`update_cache` unconditional at `:47`; deserialize
  `:103-108`, `path.exists()` prune `:113-119`, possible rewrite `:137-142`); hashing is
  parallel and good warm; serial phases are metadata loop `:50-56`, digest merge `:79-89`,
  link loop `:156-159`; globbing parallel only across patterns, not within one `**/*`
  (`:213-214`, `main.rs:32-40`). This matches Qwen3.8/Qwen4 measurements and my initial
  hot-path reading.
- **Exact measurements:** 23,513 `statx` (500-file/20,500-entry cache), 140,913 vs 40,210
  `statx` (`-c tiny tiny`), 9 reads/64 KiB and 65/512 KiB, 500 digests at `-j1` vs
  584–693 at `-j8/-j32` (17–39 % redundant), 500 `chmod`+500 `utimensat`, 5,000/5,000 and
  2,000/2,000 full hashes on duplicate-free corpora, cold 1 GB 0.16 s vs warm 0.02 s,
  2.5 GB cold 0.39 s vs warm 0.05 s, opt-level +25 % binary/no gain, Qwen4 3.5 `statx`/file
  and 2,000 files/500 dirs <10 ms. "Qwen3.8 verified the model exactly" is accurate.
- **Line citations mostly correct:** `:25`, `:46/:62/:71`, `:51/:52/:53`, `:79-89`, `:98`,
  `:100-108/:107`, `:113-119`, `:123-132`, `:134`, `:137-142`, `:148`, `:156-159`,
  `:171/:174/:182` (`:174`/`:182` indeed same `fs::metadata(hardlink)` call twice),
  `:190/:201/:204-210`, `:213-214`, `main.rs:25-30` and `32-40`, `Cargo.toml:45`,
  `README.md:211` (factorize digest TODO). Only `:219` vs `:220` is a nit.
- **Consensus/contested split directionally right:** opt-level demoted to contested with
  Qwen3.8's null and Glimmer's SIMD-dispatch caveat; parallel link demoted on Qwen3.8's
  null measurement + Glimmer's caution; parallel glob deferred as unmeasured with
  glob-semantics risk; cache lock scope deferred; thread cap contested; mutex race real
  but contention unproven (attribution errors aside).
- **§4 core guardrails correct:** don't replace BLAKE3; don't treat `path.exists()` as
  validation; keep sort/dedup; don't use README's 2017 0.47 s as baseline; no
  double-hashing bug (`new_digests` returned at `:148`, consulted at `:66-70`); don't nest
  `update_mmap_rayon` inside outer `par_iter`; don't hold inode mutex during hashing
  (NemoChonk explicit; "unanimous" overstated); don't drop sort/dedup.
- **C8→C7 gating right:** C8 Qwen3.8-only attribution correct; prerequisite for C7
  correct. C9 Glimmer provenance correct in the row. C6 "dedup candidate union once"
  preserves cache paths as valid link targets — good editorial judgment. C7's "do not
  return `live_cache` unvalidated" conclusion is right despite misattribution.
- **C1/C2/C3/C4/C5/C6/C7/C8/C9 core directions right:** C1 size prefilter measured payoff
  and cold 0.39→~0.05 s bound; C2 17–39 % redundant hashing; C3 3.5→~1.5 `statx` (~60 %
  fewer) and `:174/:182` duplicate; C4 `update_reader` choice over Qwen4's mmap-feature
  claim (Qwen4 initial error sidestepped); C5 skip-empty + clone/retain direction; C6
  honest accounting; C7 validation correctness-first; C8 2 syscalls/dup; C9 unified-pass
  alternative.
- **§5 unresolved unknowns mostly right:** cold-disk/NFS, caches ≥100k, rayon spin-wait,
  dup[0] determinism, mtime granularity/inode reuse, strategy-specific link costs, no
  benchmark harness (`cargo test` uses tiny `lipsum` files; verified in `tests/tests.rs`),
  fixture list and harness gate.
- **§6 measure-first, C8 before C7, defer parallel glob/link** are right in principle;
  the defects are ordering/fork/rationale details above, not the overall direction.

---

## Verdict

**Accept with changes.** The synthesis is substantively sound: the convergent §1 picture,
most measurements, most line references, the consensus/contested split, the C8→C7 gate,
opt-level and parallel-link demotions, and the benchmark-first gate all survive scrutiny.
It fails on attribution, one conflated quantification, one conflated throughput figure,
C1's cache-warming omission, C7's disagreement misattribution, C5's GC/clear-cache hole,
C9/C5 overclaim, and §6's fork/ordering/rationale. Required changes:

1. **Fix attribution:** opt-level camp = 2 champions (Inkling, DeepSeek), 2 hedgers
   (NemoChonk, Qwen4), 1 measured null (Qwen3.8), 1 unknown (Glimmer); mutex race not
   Qwen4; thread cap includes NemoChonk #7 and is phase-appropriate pools; lock scope
   includes Glimmer #10, DeepSeek, Inkling; parallel link includes Inkling #11; C7
   disagreement is DeepSeek caution vs Qwen3.8/Glimmer proposers, NemoChonk no
   live-cache position; C9/C5 provenance and subsumption corrected.
2. **De-conflate §1 bullet 3** (23,513 statx vs +140 % run) and **§1 bullet 1** (Qwen4
   ~2 GB/s/core wall-clock vs Qwen3.8 4–5 GB/s/core AVX-512 user-time); clarify cold
   NVMe vs device-cold; fix `:219`→`:220`; C7 current hazard vs future non-`-c` hazard.
3. **Restore caveats:** C1 cache paths must still be hashed even size-unique; distinct
   inodes; cache-first ordering/`dup[0]`; C3 parallel metadata scan and symlink semantics;
   C8 attribute tradeoff and SymLink permission caveat; C5 GC hole and `--clear-cache`
   no-op; C9 atomic write/C8 prerequisite.
4. **Fix §6 sequencing:** design memo C9-vs-C5+C7 at step 0; C6/honest accounting before
   A/B; record Qwen3.8 opt-level null rather than re-listing; C3-lite quick vs C3-full
   merged with C1/C2; C8 explicit before C7/C9; thread cap re-evaluate warm small-file
   after step 3; lock scope folded into cache redesign.
5. **Add missing items:** corrupt-cache error, eviction/TTL, sorted digest grouping,
   glob allocation trim, dry-run hygiene, cache paths as candidates, AVX-512 caveat,
   `-r` hidden dirs, profile distribution, NOT-to-do guardrails (update_cache par_iter,
   digest merge, async/io_uring, empty-file filter, flock, debug logging, strip/panic/LTO),
   README UPX size tradeoff, Qwen4 I/J cache measurement, Inkling measurements.

None of these changes overturn the summary's conclusions; they correct who said what,
which numbers mean what, and the order of the middle steps.
