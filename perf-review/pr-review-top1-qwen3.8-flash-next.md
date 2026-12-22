# Combined review — Top 1 (size + inode pre-filter), strata/qwen3.8-flash-next, 2026-12-21

Spec: `perf-review/FINAL-PLAN.md` §4 "Top 1 — Hash only size-colliding,
distinct-inode candidates". Base `master` @ `94a6ec6`. Six local branches,
reviewed with `git diff master...<branch>`; no branch, worktree, source or
existing perf-review file was modified.

Note: this reviewer's own branch (`qwen3.8-flash-next`, 0a55675) is included;
findings there are stated explicitly so they can be discounted.

### How this review was verified (all measurements reproduced locally)

- `cargo test` in **all six worktrees: green** (1 unit + 14–17 integration +
  9 doc tests). Only build warnings are the two pre-existing `Cargo.toml`
  manifest warnings, identical on master. No branch was skipped.
- `cargo fmt --all --check` (a CI gate, `.github/workflows/ci.yml:200`) and
  `cargo clippy --all-targets` (`ci.yml:213`, run there as `-D warnings`) in
  all six: **master is clean**; qwen4, qwen3.8, inkling and deepseek **fail
  rustfmt**; deepseek **adds a clippy warning** (`src/hld.rs:68`,
  `or_insert_with(Vec::new)` → `or_default()`). nemochonk and glimmer pass both.
- Digest-count + CPU measurements with the built binaries (dry-run, `-j 1`), on
  a 3000-file unique-size corpus (345 MB) and a 2500-file duplicate-heavy
  corpus (1000 same-content pairs + 500 unique-size decoys):
  - unique-size corpus: master **3000 digests, 0.14 s user / 0.20 s wall**;
    all six branches **0 digests, 0.04 s user / 0.06–0.07 s wall** (≈3.3×).
  - duplicate corpus: master **2500 digests, 0.16 s user**; branches **2000
    digests, 0.09–0.11 s user** (qwen4 cheapest grouping at 0.09, glimmer and
    deepseek 0.11). No branch is slower than master.
  - hardlink farm of 3 paths, unique size: master **hashed it 3×** (the
    `Mutex`/`ino_map` read-then-insert race) and reported **24 B saved in the
    deduplication of 2 files** although nothing was linked; all six report
    **0 digests, 0 B, 0 files**.
- Behavioural probes (see Per-branch/Cross-branch): stale-cache cross-size
  linking, `-c`∩`FILE` overlap, farm-alone, unique-size unreadable file,
  `dup[0]` determinism, link-order fidelity.

Spec conformance baseline (all six must satisfy): group by `(dev,ino)` with
first-occurrence order; group distinct inodes by size; hash a representative
only when ≥2 distinct inodes share a size; expand the digest to every path in
the inode group; cache lookup per inode group; `update_cache` untouched;
preserve empty-file exclusion, `dup[0]` = first occurrence, error propagation;
tests for unique-size corpus, duplicate pairs, hardlink farm, existing cache
tests.

## Per-branch findings

### perf/top1-size-inode/qwen4-35b (ca922d1) — `cargo test` 1 + 15 + 9 green

- **Correctness vs spec:** Conforms. `group_of_ino`/`group_sizes`/`group_paths`
  build inode groups in `chain(caches, paths)` order; `size_ino_count` counts
  distinct inode groups per size; `candidates` filtered at `>= 2`; cache-first
  via `group.iter().find_map(cache.get(*path))`, else `file_digest(group[0])`.
  Merge iterates `path_inos` in order, so master's exact chain order — and thus
  `dup[0]` and the link sequence — is preserved. `update_cache` untouched;
  empty-file filter and error propagation preserved.
- **Test quality:** 3 new tests (`unique_sizes_are_not_hashed`,
  `duplicate_pair_found_among_unique_sizes` — the mixed decoy case — and
  `hardlink_farm_hashed_once_per_inode`). Presence-based assertions only; no
  digest `count()`; no farm-alone case; no same-size/different-content case.
  `unreadable_file` repaired with a same-size twin.
- **Risks:** Low. Cheapest grouping of the six in the `-j 1` duplicate
  benchmark (0.09 s user vs 0.11 s for glimmer/deepseek). **Fails `cargo fmt
  --all --check`** (`tests/tests.rs:392`) → would fail the CI rustfmt job.
- **Verdict: accept with changes** (run `cargo fmt`; add farm-alone,
  same-size/different-content and exact-count assertions).

### perf/top1-size-inode/qwen3.8-flash-next (0a55675) — `cargo test` 1 + 14 + 9 green

*(own branch — discount accordingly)*

- **Correctness vs spec:** Conforms. `ino_groups: HashMap<(dev,ino),(size,
  paths)>` (first occurrence = `group[0]`), `size_groups: HashMap<size,
  Vec<inode>>` filtered at `inos.len() >= 2`; per-group digest is cache-first
  (`find_map`) else `file_digest(group[0])`; merge iterates `path_inos` so
  chain order and `dup[0]` are preserved. Candidate iteration order is
  HashMap-nondeterministic but groups are hashed independently, so output is
  deterministic (verified: identical `dup[0]` and link sequence vs master on the
  interleaved probe). `update_cache` untouched.
- **Test quality:** Only 2 new tests, but the strictest assertions in the
  council: `.count(1)` on each expected digest line, `contains(...).not()` on
  the farm siblings, the `hardlinking` message, and final inode equality.
  Missing the mixed unique-size decoy, farm-alone, and same-size/different-content
  cases that other branches cover.
- **Risks:** Low. Two HashMaps of inodes/paths (more allocation than the
  Vec-index variants); immaterial at measured scale. **Fails `cargo fmt
  --all --check`** (`tests/tests.rs:138`).
- **Verdict: accept with changes** (run `cargo fmt`; adopt glimmer's test set).

### perf/top1-size-inode/inkling-2-mini (f93b526) — `cargo test` 1 + 15 + 9 green

- **Correctness vs spec:** Conforms. `group_idx` + parallel `group_ino` /
  `group_paths` / `group_size` vecs; `size_count >= 2`; cache-first per group;
  digests re-keyed into `digest_by_inode` and merged by iterating `path_inos`
  (chain order, `dup[0]` preserved). `update_cache` untouched. Farm test also
  confirms master's accounting (`2 files`, `2 × size`) is *not* altered — the
  right call for Top 1, which must not touch Top 2's accounting.
- **Test quality:** 3 new tests (`unique_size_corpus_no_digest`,
  `duplicate_pair_still_found`, `hardlink_farm_hashed_once_per_inode`) with
  byte/file-count assertions, which is good coverage of "nothing else changed".
  Presence-based only for digests; no farm-alone, no same-size/different-content.
- **Risks:** Low. Extra pass to build `digest_by_inode`; four parallel
  collections to keep in sync is the most maintenance-prone shape of the six.
  **Fails `cargo fmt --all --check`** (`tests/tests.rs:387`).
- **Verdict: accept with changes** (run `cargo fmt`; collapse the four parallel
  vecs into one group struct; add the missing two cases).

### perf/top1-size-inode/deepseek-1214 (02487a8) — `cargo test` 1 + 15 + 9 green

- **Correctness vs spec:** Conforms to the *letter* of the spec, and is the only
  branch that preserves master's semantics exactly: it applies the **cache
  lookup before the size filter** (`paths.iter().find_map(cache.get)` returns
  `Some` regardless of size; only the *hashing* is gated), and merges
  **group-major** (`inode_order` × group paths) rather than chain order.
  `dup[0]` is still the first occurrence (verified: identical `dup[0]` to master
  in the cache-first probe) but the *sequence* of link operations differs
  (`z↔b "already hardlinked"` emitted before `hardlinking z and a`, master's
  order is the reverse).
- **The ordering choice is not cosmetic.** Reproduced locally: warm `-c a.txt`
  (10 B, content A), then rewrite `a.txt` to 20 B, then run with
  `--cache a.txt --cache f.txt` where `f.txt` is 10 B content A. **master and
  deepseek both hardlink `f.txt` onto `a.txt`** — `f.txt`'s content is silently
  replaced by `a.txt`'s 20-byte content (verified `f.txt` == `AAAAAAAAAABBBBBBBBBB`,
  20 B, same inode). The other five report `0 B … 0 files`. So deepseek keeps a
  real stale-cache data-loss path that the other five accidentally close.
- **Test quality:** 3 new tests, including the best decoy test
  (`duplicate_pair_found_while_unique_size_not_hashed`) and byte-count
  assertions. In `hardlink_farm_hashed_once_per_inode` the twin has the same
  *size* but different content, so the "pair is linked" outcome is never
  asserted. Presence-based digest assertions only; no farm-alone.
- **Risks:** **Fails both CI gates** — rustfmt (`tests/tests.rs:155`) and
  clippy `-D warnings` (`src/hld.rs:68`). Double HashMap lookups
  (`contains_key` then `entry`, `.get(inode).unwrap()` twice) add cost and
  panic-shaped code. Grouping was the joint-slowest in the `-j 1` benchmark
  (0.11 s user vs qwen4's 0.09).
- **Verdict: needs-work** (fmt + clippy are hard blockers; the
  cache-before-size-filter ordering must be an explicit, documented, tested
  council decision, not an incidental one).

### perf/top1-size-inode/nemochonk-maya-m (140e2d4) — `cargo test` 1 + 14 + 9 green

- **Correctness vs spec:** Conforms. `inode_groups: Vec<(size, paths)>` +
  `inode_indices` map; `size_counts >= 2` gate; cache-first per group; merge
  iterates `path_inos` via `inode_indices[&inode]` → chain order and `dup[0]`
  preserved. `update_cache` untouched. Compact and the easiest of the six to
  read.
- **Test quality:** **Weakest of the six (43 test lines, 2 tests).**
  `hardlink_farm_is_hashed_once_per_inode` runs `--dry-run`, so the spec item
  "duplicate pairs still found" is only covered indirectly by pre-existing
  master tests; nothing asserts that the pair is actually linked. No mixed
  decoy, no farm-alone, no same-size/different-content. It does use the exact
  `matches("debug: computing digest").count() == 2` assertion, which is the
  strongest form. Commit message is a single line — no recorded semantics.
- **Risks:** Low code risk. **Clean fmt and clippy.** Minor readability nit:
  shadowing the `assert` identifier (`let assert = hld!(...)...`).
- **Verdict: accept with changes** (tests must actually exercise a real run;
  expand the commit message).

### perf/top1-size-inode/glimmer (1329b61) — `cargo test` 1 + 17 + 9 green

- **Correctness vs spec:** Conforms to the 5/6 consensus semantics (the whole
  inode group is gated: no cached digest is used for a size-unique group).
  `groups: Vec<((dev,ino), size, paths)>` + `group_index`; `size_counts >= 2`;
  cache-first per group; digests expanded back into a `Vec<(&PathBuf, Hash)>`
  so **master's final merge loop is untouched** — the smallest delta to the rest
  of the function of any branch. One deviation: the expansion is **group-major**
  (`candidate_groups.iter().zip(group_digests)`), so the link sequence differs
  from master (verified: `z↔b "already hardlinked"` before `hardlinking z and a`,
  opposite to master). `dup[0]` is still the first occurrence in every probe —
  each group's first path is its first occurrence and groups are created in
  first-occurrence order — so the final state is identical.
- **Test quality: best of the six (175 lines, 5 tests, the only superset).**
  `unique_sizes_are_not_hashed`, `only_size_colliding_files_are_hashed` (two
  decoys, byte-count assertions, inode assertions),
  `same_size_different_content_is_not_deduplicated` (only branch with this),
  `hardlink_farm_is_hashed_once_per_inode` (exact digest count 2 + inode
  equality), `hardlink_farm_alone_is_not_hashed` (**only branch that tests the
  farm-alone case at all**, and it is the only branch where the user-visible
  change vs master — `24 B saved in the deduplication of 2 files` → `0 B … 0
  files` — is pinned by a test). **Clean fmt and clippy.**
  Caveat: `unreadable_file` was changed to make `bar` (the first-occurring
  path) the unreadable file, which silently changes what the test asserts
  (master asserted the sole file's error); coverage is equivalent but the
  substitution is undocumented.
- **Risks:** Extra allocations (`candidate_groups` Vec-of-Vec plus a rebuilt
  `digests` Vec) — the joint-slowest grouping in the `-j 1` duplicate benchmark
  (0.11 s user vs qwen4 0.09), still faster than master. Group-major merge order
  is the one non-consensus choice.
- **Verdict: accept** (with the merge-order adjustment below).

## Cross-branch comparison

**What all six get right.** Every branch: groups by `(dev,ino)` (so same-ino
cross-device collisions cannot merge), first occurrence is the representative,
gates on **distinct inodes per size** (not paths per size — a farm alone does
not qualify), expands the digest to the whole group, leaves `update_cache`
untouched (so unique-size `-c` paths still warm the cache:
`deduplication_with_cache` passes unchanged in all six), and deletes
`Mutex`/`ino_map`. Removing that map is a second, independent win: master
hashed a 3-path farm **3×** because of the read-then-insert race; all six hash
it 0×. `dup[0]` = first occurrence held in every probe, including cache-first
and interleaved-group fixtures.

**Common defects.**

1. **No branch documents the behaviour deltas Top 1 introduces vs master.**
   Two are user-visible and verified here:
   - Same-inode-only groups no longer form duplicate groups: farm alone goes
     from `24 B saved in the deduplication of 2 files` (+3 digests) to `0 B … 0
     files`; the `-c`∩`FILE` overlap goes from `14 B saved in the deduplication
     of 1 files` (+ a spurious "already hardlinked" line) to `0 B … 0 files`.
     This is a *fix*, but it lands on Top 2's accounting remit and is tested
     only by glimmer.
   - Error reporting is weakened: a **unique-size unreadable file now exits 0
     with no message** on all six (verified), where master fails with
     `error: …: Permission denied (os error 13)`. All six instead *repaired the
     existing test* by adding a same-size twin — i.e. they preserved the test
     while changing the behaviour, and none added a test or a sentence about
     the new semantics. (New failures remain a strict subset of master's, so
     this is a policy call, not a bug — but it must be recorded.)
2. **Four of six fail a CI gate they will be merged through:** rustfmt fails on
   qwen4, qwen3.8, inkling and deepseek; clippy `-D warnings` fails on deepseek.
3. **The cache-lookup / size-filter ordering is decided by accident.** Five
   gate the group (spec's intent and strictly safer); deepseek follows the
   literal wording and is the only one that still performs the stale-cache
   cross-size link that destroys a file's content (master does too). The council
   has not recorded which is intended.
4. **Assertion style is mostly presence-based.** Only qwen3.8, nemochonk and
   glimmer assert exact digest counts; only glimmer asserts inode equality for
   the farm case; only deepseek and inkling pin the byte/file totals that Top 1
   must not change.
5. **Link-order fidelity:** qwen4, qwen3.8, inkling and nemochonk preserve
   `chain(caches, paths)` order in the merge; glimmer and deepseek emit
   group-major order. `dup[0]` and final state are unaffected in every probe,
   but any test or log-diff that assumes the order of `hardlinking` lines is
   affected.
6. No branch added the plan's step-0 fixtures (`-c`∩`FILE` overlap,
   large-cache, already-linked tree) or the cold-fixture harness.

## Consensus pick

**`perf/top1-size-inode/glimmer` (1329b61) is the branch to build on.**

- It implements the 5/6 consensus semantics (group gating, `update_cache`
  untouched, no prefix hashing) and is the only branch that is simultaneously
  **rustfmt-clean and clippy-clean** — the two gates every other candidate needs
  a follow-up commit for.
- Its test suite is a **superset of every other branch's coverage** (unique
  corpus, colliding pair with two decoys, same-size/different-content, farm
  with exact count 2, farm alone) and is the only suite that pins the
  user-visible change vs master rather than leaving it implicit. Landing Top 1
  with the weakest documentation and the strongest tests is the wrong trade;
  glimmer inverts it correctly.
- Its diff leaves master's merge loop intact, so a later Top 2/Top 3 change can
  be rebased onto it with the least conflict.

Its one non-consensus choice — group-major expansion — should be replaced with
the chain-order merge used by qwen4 / qwen3.8 / inkling / nemochonk
(`for (path, ino, _) in &path_inos` + an `inode → digest` map), which is a
~5-line change to glimmer's expansion loop and is what four of six already do.
Runner-up: **qwen4-35b** if the council weights ordering fidelity and grouping
cost above test breadth — it already has the consensus merge and the cheapest
grouping, but it needs `cargo fmt` and three more test cases.

## Required adjustments (prioritised)

1. **Unblock CI (all six).** Run `cargo fmt --all` on qwen4, qwen3.8, inkling,
   deepseek; `cargo clippy --all-targets -- -D warnings` on deepseek
   (`src/hld.rs:68` → `or_default()`). Then re-run the full suite. Nothing else
   should be reviewed before this.
2. **Decide and document the cache-vs-size ordering (blocking for deepseek,
   documentation for the rest).** Add a regression test for the
   stale-cache/`-c` sequence reproduced above (warm `-c a.txt` → change `a.txt`'s
   size → run with `--cache a.txt --cache f.txt`) and state explicitly whether
   hld may link files whose sizes differ because a path-keyed cache digest is
   stale. Recommendation: adopt the group-gated ordering (5/6, closes the data
   loss), keep it out of Top 1's commit *message* as an explicit note, and track
   the real fix (`(dev,ino,size,mtime)` cache validation) in the plan's step 2.
   If the council instead wants master-faithful semantics, deepseek's shape is
   the one to keep — but then this review's data-loss reproduction must ship as
   a documented known-hazard test, not stay undiscovered.
3. **Record the error-reporting change and test it.** Add a test for the new
   behaviour (unique-size file with mode `000` → exit 0, no `error:` line) next
   to the repaired `unreadable_file`, and say in the commit/README that hld no
   longer opens files whose size cannot have a duplicate. Do not leave the
   change inferable only from a fixture edit.
4. **Restore chain-order merge in glimmer and deepseek** (or state in the
   branch description that link order is now group-major) so log-based
   assertions and Top 2's per-link accounting stay comparable across branches.
5. **Raise the test floor to glimmer's set** on whichever branch lands:
   unique corpus, colliding pair with unique-size decoys, same-size/different
   content, farm + same-size twin with exact digest `count(2)` and inode
   equality, farm alone with `0 B … 0 files`, plus master's byte/file totals in
   the farm-with-twin case (deepseek/inkling already assert these) so Top 1 is
   provably not an accounting change. nemochonk in particular must drop
   `--dry-run` in its farm test so linking is actually verified.
6. **Add the plan's step-0 fixtures to the landed branch:** `-c` path also
   passed as `FILE` (behaviour differs across branches: 1 file vs 0 files), an
   already-linked tree, and a large pre-seeded cache; commit the corpora +
   timing script (the 3000-file unique corpus showing 3000→0 digests and
   0.14 s→0.04 s user at `-j 1`, and the duplicate corpus showing no regression
   0.16 s→0.09–0.11 s) so Top 2 and Top 3 can be measured against the same base.
7. **Minor cleanups while touching the code:** nemochonk's shadowed `assert`
   binding and terse commit message; deepseek's redundant
   `contains_key`+`entry` and `unwrap()` lookups; qwen3.8's two HashMaps of
   inodes could collapse into glimmer's single `Vec<((dev,ino), size, paths)>`
   shape; inkling's four parallel group vecs into one struct.
