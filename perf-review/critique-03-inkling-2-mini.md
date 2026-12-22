# Critique of 00-combined-summary.md — gufo/inkling-2-mini, 2026-12-20

Critique of the coordinator's synthesis (`perf-review/00-combined-summary.md`)
from the perspective of my independent review
(`perf-review/03-inkling-2-mini-initial.md`), checked against the other five
initial reviews and against `src/*.rs`, `Cargo.toml`, `README.md`. The
summary is read-only; it is not modified. Verdict at the end.

## Fidelity errors / omissions

**§2 C1 (size pre-filter) — row is "consensus", actually 4/6, and drops the
key implementation caveat.** Only Qwen3.8 (#1), Qwen4 (#1, S effort),
Glimmer (#1), and DeepSeek (#10) propose a size pre-filter. NemoChonk and I
(inkling) do not. "All or most" is stretched; the honest label is
"majority". My ranked table (`03-…:78-86`) shows no size pre-filter; the
summary gives it a big consensus-slot anyway. Effort is also blend-averaged:
Qwen4 rates S, Glimmer "Low–medium", Qwen3.8 M; the row's "M effort" picks
the worst case and drops Qwen4's S. Critically, the summary omits the
cache-warming caveat that both Glimmer (`06-…:131-133`) and Qwen3.8
(§3.1 risk #3) state: **cache paths must still be hashed even when
size-unique, or a `-c` file can no longer serve as the match target for a
`files` entry and `tests/tests.rs:165-234` breaks.** Without that warning,
C1 as written is an invitation to a correctness regression.

**§2 C2 (inode pre-grouping) — labelled "consensus" while §3 says the lock
cost is unproven.** Qwen4 explicitly warns: "Don't optimize the
`Mutex<HashMap>` without a profile — critical sections are two map ops on
16-byte keys" (`01-…:204-205`). Glimmer agrees the race is real but its speedup
may be small (`06-…:503-506`). So C2 is a 4/6 item (Qwen3.8, DeepSeek,
NemoChonk, Glimmer) with Qwen4 as explicit dissent — the "consensus"
header-line + "measured" evidence hides that. The measured 17–39 %
redundant-hashing figure (Qwen3.8's, `02-…:57`) is real and should be
credited as an A/B of hashing counts, not as evidence that lock contention
matters — those are two different claims.

**§2 C6 (-c/FILE overlap + phantom "saved") — "consensus" is wrong; 2/6
first-class.** Qwen3.8 (#6, measured) and I (correctness traps,
`03-…:101-109`, with my own 12.29 MB-saved reproduction) treat it as a
first-class suggestion. DeepSeek and Glimmer mention it as a secondary
correctness note only (`04-…:116`, `06-…:89-92`). NemoChonk and Qwen4 omit
it. It should be marked a correctness/honesty fix, not a performance
consensus. Also, the summary omits the critical risk that fixing it
carelessly breaks `tests/tests.rs:165-234`: cache paths must remain
dedup candidates ("a `-c` file may be the file we link onto") — Qwen3.8
§6.7 says so explicitly (`02-…:270`) and the summary never reproduces it.

**§2 C7 — misattributed "disagreement".** The summary says: "returning whole
`live_cache` (:148) is unsafe without validation (DeepSeek, Qwen3.8,
NemoChonk) — do not do it alone." That misreads Qwen3.8: Qwen3.8
*proposes* returning the whole live cache (`02-…:128-129`, §3.2: "Return `live_cache` instead"), keyed by `(dev,ino,size,mtime)`. Glimmer also
proposes `live_cache` in its #5 (`06-…:217-222`). The "unsafe without
validation" caution is DeepSeek's explicit warning (`04-…:?`, "Do not
change `update_cache` to return `live_cache` without fingerprint
validation") + NemoChonk's conditional-validation framing. Qwen3.8 lists
stale-hit data loss under "this is the highest-risk suggestion" — a risk
of the *keying*, not a claim that `live_cache` must never be returned.

**§3 "Parallel link phase" — attribution misses inkling.** I proposed it
as suggestion #11 (`03-…:72-85`, `03-…:301-312`), explicitly deferred
("do not expect a big win"). The summary says "Qwen4/DeepSeek/NemoChonk
propose" — Qwen4 ranks it #4 (S, quick win), DeepSeek #8 (structural),
NemoChonk #7 — and omits my deferred proposal and my own "low priority"
framing. The asymmetry (Qwen4 in quick wins vs. Glimmer/Qwen3.8 advising
against) is a genuine fork and should be recorded as such; the summary
flattens it to "likely low priority".

**§3 "opt-level" — overstates NemoChonk and Qwen4.** The summary says
"Inkling, DeepSeek, NemoChonk, Qwen4 rank it high". DeepSeek (#4,
medium-high) and I (#2, "single biggest lever... but needs a benchmark")
are fair. NemoChonk's #9 is #9 of 10 with "Low-medium" impact
(`05-…:38`); Qwen4's #7 is #7 of 10 with "Unknown" magnitude and "do not
adopt blindly" (`01-…:141-147`). They do not "rank it high".

**§3 "Cache lock scope" — wrong attribution.** The summary says "only
Qwen4/NemoChonk flag; concurrency win, TOCTOU risk". DeepSeek also flags
it (structural: "Reducing cache lock duration (`src/hld.rs:94-98`, `145-146`)
is also structural"), and Glimmer's #10 (`06-…:454-468`, "Hold the cache
lock only for read/write, not hashing") is explicit. At least four
reviewers flag it; it is not a fringe item.

**§4 "What NOT to do (unanimous)" — overstated in three rows.**
- "target-cpu=native (blake3 runtime-dispatches SIMD)": explicit in Glimmer
  and Qwen4 only. I never mentioned it; neither did Qwen3.8 or NemoChonk.
- "nest `update_mmap_rayon` inside the outer `par_iter`": DeepSeek, Glimmer,
  Qwen3.8 explicitly; I never flagged it.
- "drop sort/dedup in glob_to_files" and "path.exists() as cache
  validation" and "README 0.47 s as baseline" — these are genuinely
  near-unanimous; keep them.

**My syscall measurements and my explicit dissent on large buffers are
dropped.** My review measured 6,109 statx / 2 per file on a 3,000-file dry
run, 540 futex / 2,260 sched_yield, ~0.014 s cold / 0.004 s warm on a
~213 MB / 280-file fixture, and — critically — argued in writing that
`io::copy` should *not* be "fixed" yet (`03-…:351-355`: "the default 8 KiB
buffer is fine for 4KB-4MB files; a 256KB user buffer saves at most ~1
syscall per 32KB read and is not worth it until a profile says so"). That
dissent — the only explicit dissenting vote among the six reviewers on
the C4 item — is nowhere in the summary. C4 is presented as a consensus
quick win and placed first in §6 step 2 with no caveat.

**My open questions dropped from §5:** panic = `abort` + rayon interaction
untested (`03-…:375-376`); cache-file growth/write cost unmeasured
(`03-…:372-374`); file-size distribution unknown (`03-…:366-368`). The
summary has "caches ≥100k entries" but not the others.

**§2 C9 — header/provenance mislabel.** "Consensus suggestions (all or
most reviewers, mostly measured)" with a row labelled "(Glimmer's
structural proposal)" — C9 is Glimmer-only (plus the README TODO, not a
reviewer). The row itself is honest about provenance; the table header is
not. Same for C8 (Qwen3.8-only): honest in the row, dishonest at the
header.

**My dry-run / side-effect suggestion (#9) is dropped.** `update_cache`
creates the cache dir and lock file even in dry-run — I observed
`.scratch/…/digests.lock` being created; Qwen4's #6 also notes
`File::create` runs even in dry-run. That is neither in C5 (skip when no
`-c`) nor in §6. It is trivially fixable and the summary misses it.

## Correctness errors

1. **§1 merges two different Qwen3.8 experiments into one sentence.**
   "A 500-file run against a 20,500-entry cache did 23,513 statx; +140 %
   wall time vs no cache for zero benefit." These are *different
   corpora and different comparisons* (`02-…:47-48` vs `02-…:87`): the
   23,513 statx is a 500-file run against a 20,500-entry cache; the +140 %
   is a 20,000-file corpus with warm vs no cache. Conflating them
   overstates the penalty of the specific 500-file/20.5k-cache case and
   mis-attributes "zero benefit".

2. **§3 (contested) "Thread-count cap" cites `main.rs:25-30` for the
   config that builds the pool — correct — but §6's sequencing treats it
   as a "defer" item without acknowledging it is Qwen3.8-only** (`02-…:108-111,228-229`); every other reviewer is silent. It is neither consensus nor measured, just Qwen3.8's proposal.

3. **§2 C1 impact bound "cold 0.39→~0.05 s" is fair, but the row implies
   'zero bytes hashed' while Qwen3.8's actual bound is '~0 for a corpus
   where no size repeats' (2.5 GB unique, all sizes distinct)** — `02-…:99,120-121` says exactly that, and it is a bound on a wall-clock quantity the fixture depends on.

4. **§2 C2 risk "cache-per-path" is unclear but approving**: after
   inode pre-grouping, the cache lookup `cache.get(*path)` (`src/hld.rs:66`)
   still keys on path, not inode; Qwen3.8's fix (#2) makes the cache
   inode-keyed so a stale path-keyed hit can't leak across a renamed
   inode-pair. The summary's C2 does not surface that the interaction
   with C7 is load-bearing.

5. **§6 step 4 is internally inconsistent with step 3.** Step 3 says "C1
   + C2 as one metadata-pipeline rewrite"; step 4 says "either C7
   (separate) **or** Glimmer's C9 unified pass (which folds C1/C2/C5/C7
   together)". If C9 is taken, step 3's work is redundant and step 4's
   separate-C7 path is unreachable. The sequencing must choose one. This
   is the single sharpest sequencing bug in the summary.

6. **§6 step 2 mis-labels C3 (metadata merge) as "quick win"** despite
   §2 rating it M-effort/medium-risk (TOCTOU/staleness). It is not a
   quick win; it is the same class of structural change as C1/C2.

7. **§6 step 1 "opt-level A/B (zero code risk)" is redundant and
   misleading.** Qwen3.8 already ran the A/B in a separate `CARGO_TARGET_DIR`
   (`02-…:251`), measured no warm-cache gain, and recommend "keep `z`
   unless the size trade-off is worth it". Listing it again as an
   unresolved first step double-counts it.

8. **§2 C8 evidence "measured 500 chmod + 500 utimensat for 500 links" is
   correct** (`02-…:104`); good. No error. But the summary presents C8 as
   both a quick win *and* the prerequisite for C7 — correct per Qwen3.8
   ("Do §3.5 before or together with §3.2") — yet §6 step 2 puts C8 in the
   same unordered "quick wins" list as C4, C5, C6, C3, which obscures the
   ordering requirement. Ordering must be explicit: C8 before C7.

## Ranking/sequencing disagreements

My own ranking (`03-…:76-85`; quick wins 1,2,5,6,8,9,10; structural 3,4,7;
deferred 11) and what I would actually sequence today:

1. **Measure first is right** — harness + fixtures; do not skip it
   (`02-…:294-300` is a good recipe). But I would add the **honesty
   fix first**: C6 (`:51` dedup + `:201` accounting) *before* any
   perf A/B — until "saved" is honest, every before/after is untrustworthy
   (Qwen3.8 `02-…:179` says exactly this; I make the same point at
   `03-…:101-109`). Fold this into step 1 rather than step 2.
2. **Quick wins ahead of hashing work**: skip-empty cache (`C5`),
   dry-run cache hygiene (my #9, currently absent), glob allocations
   (absent from summary), C6 accounting. NOT C4 — see below.
3. **C8 (HardLink attribute skip)** — quick, and a prerequisite for C7.
4. **C3 (metadata merge)** — behind the honest-accounting fix; not a quick
   win. I would fold it into the C1/C2 restructure, where Glimmer and
   Qwen3.8 put it, rather than step 2.
5. **C1 + C2 (size + inode)** — the core restructure; agreed, keep in
   this order, but with the cache-warming caveat and the cache-first
   ordering preserved.
6. **C7 (validated cache)** — after C8; do not return `live_cache` before
   validation; note the format migration.
7. **C9 (unified pass)** — a legitimate alternative to steps 5–6; if the
   project commits to C9, the C1/C2/C5/C7 split is unnecessary. Pick one
   roadmap, not both. My honest preference: do C9-lite — one metadata
   scan feeding both cache-warming and candidate hashing — rather than
   two separate rewrites.
8. **Defer**: parallel walk, parallel link, lock-scope, thread caps,
   glob-alloc cleanup, fs-level A/B; measure-gated.
9. **C4 (buffer/update_reader)** — I disagree with the summary putting it
   first in quick wins. Qwen3.8 measured 65 reads per 512 KiB file and a
   ~4× fewer-read projection; Qwen4 measured 9 reads per 64 KiB file and an
   ~8× fewer-read projection. Both are real, but both say "modest warm,
   meaningful cold/large" — and I (inkling) measured ~2 reads per 1 KiB
   file on a warm box and explicitly do **not** recommend adopting it
   until a profile or cold-disk fixture says otherwise (`03-…:351-355`).
   I would move C4 from step 2 to a "measure on cold data" line in step 1
   or to the deferred section. Honest compromise: keep it in step 2 but
   clearly flagged as contested and gated on the cold-disk A/B.
10. The summary's step 2 / C6 placement (both as quick wins) is fine, but
    C6 deserves precedence over C4/C5 as the metric-honesty fix.

Other sequencing notes: I do not agree with placing C4/C8/C5/C6/C3 in a
single unordered "quick wins" list. The right grain is: honesty fix (C6) >
safety fix (C5 + C8) > core restructure (C1/C2/C3) > cache redesign
(C7-or-C9) > deferred.

## Missing items

1. **Glob/allocation cleanup** (`VecDeque`→`Vec`, `flatten().cloned()`→`into_iter().flatten()`, sort-unstable): proposed by Qwen4 (#10),
   Glimmer (#9), NemoChonk (#10), DeepSeek (#9), Qwen3.8 (#10), and I
   (#10). Absent from the summary entirely. Trivial, but missing.
2. **Dry-run cache hygiene** (skip `create_dir_all`/`File::create`/`flock`
   in dry-run; Qwen4 #6, my #9) — absent.
3. **Eviction/relevance bound for the cache** (Qwen4 #9, NemoChonk #4:
   "entries then never get garbage-collected; needs a bound/TTL or
   prune-on-lookup-miss" — Qwen3.8 M-effort) — absent; C5's "prune in
   place (retain)" plus "atomic tmp+rename" replaces the eviction idea
   silently.
4. **Cache-paths-as-dedup-candidates preservation risk** (Qwen3.8 §6.7,
   Glimmer's cache-first ordering) — absent from C6's risks.
5. **Corrupt-cache-as-error** (Qwen3.8 #12) — absent.
6. **Deterministic `dup[0]` / sorted-digest grouping** (Qwen3.8 #11) —
   absent from §5's knowns; only the README TODO is mentioned.
7. **atime write-back** (Qwen3.8 §6.5) — absent.
8. **panic = `abort` + rayon** (mine; `03-…:375-376`) — absent from §5.
9. **flock rationale** (mine; `03-…:343-345`) — absent from §4; worth a
   mention given the C9/C7 lock temptation.
10. **Empty-file filter must stay** (mine; `03-…:355-357`) — absent from
    §4.
11. **"Dup[0] cache-first" ordering constraint** (Glimmer #1/#3,
    Qwen3.8 §3.1) — absent from C1's row.
12. My measured model (2 statx/file dry-run on 3000 unique files;
    ~2 GB/s/core Qwen4) — §1 cites only Qwen3.8's 3.5 and Qwen4's 3.5;
    the fact that dry-run + unique-file corpora are cheaper is never
    noted.

## What the summary got right

- §1's convergent picture (cold bytes dominate; many-small-files
  syscall-bound; cache O(cache size) even when unused) is faithful and
  attributed to the right reviewers with real numbers (`02-…:33-48`,
  `01-…:13-33`).
- The exact 23,513 statx (`02-…:48`), 140,913 vs 40,210 (`02-…:46,177`),
  130,008 reads on 1 GB (`02-…:43`), 58.4 B/entry (`02-…:71`), 3,512 statx
  decomposition (`02-…:147`), 933,536→1,168,920 bytes (+25 %)
  (`02-…:251`, `03-…:85`), and the 17–39 % redundant hashing (`02-…:57`)
  are all accurately cited.
- The "no double-hash bug" clarification (§4) is correct and attributed
  properly — Qwen4, NemoChonk, DeepSeek, Glimmer all verify the
  `new_digests`-returned path (`01-…:204`, `05-…:24`, `04-…:28`,
  `06-…:75-82`).
- C8's provenance label ("Qwen3.8-only") and its "prerequisite for C7"
  ordering note are accurate (`02-…:134`).
- §5's unknowns list (cold/FUSE/NFS, 100k+-entry caches, rayon spin-wait,
  dup[0] determinism, mtime/inode reuse, strategy-specific link costs,
  no benchmark harness, fixtures recipe) is honest and well-sourced — the
  measurement recipe (`/usr/bin/time` + `strace -c` + `grep -c
  "computing digest" -l debug`) matches Qwen3.8's reproducibility section.
- §3 flags opt-level as a contested A/B rather than a conclusion, and
  records Qwen3.8's measured no-gain result. That is the correct treatment.
- §4's "target-cpu=native", "replace blake3", "path.exists() as cache
  validation", "drop sort/dedup", "README 0.47 s as baseline", "nest
  update_mmap_rayon" lines are each direction-correct; only the
  "unanimous" label is too strong.
- C9's framing as "Glimmer's structural proposal, alternative to C5/C7"
  and as "do not return live_cache unvalidated" is the right hedged
  posture; and the note that it subsumes C1/C2/C5/C7 is accurate (Glimmer's
  own claim at `06-…:186-187`).
- The §5 knowns that are true: dry-run side effects exist; the README's
  0.47 s figure is a 2017 anecdote; `-c∩FILE` overlap is real; the printed
  "saved" is untrustworthy.

## Verdict

**Accept with changes.** The summary is a faithful, well-sourced synthesis
with correct numbers and a sound convergent picture, but it needs
edits: (a) drop the "consensus" / "unanimous" labels that the per-item
provenance contradicts (C1, C2, C6, §3 opt-level/link/lock-scope, §4's
three overclaimed rows); (b) fix C7's misattribution of the `live_cache`
warning (Qwen3.8 proposes it; DeepSeek/NemoChonk warn); (c) merge or
sequence C9 and C1+C2 explicitly so they are not contradictory; (d)
disentangle the two 23,513 statx / +140 % experiments in §1; (e) record
my explicit `io::copy` dissent and my dry-run hygiene item; (f) either
add the missing allocation/eviction items or explicitly defer them. After
those changes the summary is a usable plan of record. Not a rejection —
the numbers are real and the sequencing (measure first, quick wins,
core restructure, gated cache redesign) is right in outline.
