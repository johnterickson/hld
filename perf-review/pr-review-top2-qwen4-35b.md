# Top 2 PR review — honest link accounting + HardLink attribute policy + single stat

Model: `gufo/qwen4-35b`. Change: Top 2 (`src/hld.rs` `hardlink_deduplicate` /
`file_hardlinks` only). Date: 2026-12-21. Base: `master` @ `94a6ec6`. All six
implementations are local branches; no branch/worktree, source file, or
existing `perf-review` file was modified by this review.

Test execution: `cargo test` was run in **all six** worktrees; every run
passed with no skips. Integration-suite counts: qwen4 16, qwen3.8 17,
inkling 16, deepseek 16, nemochonk 16, glimmer 16; each run also passed the
1-test unit suite and the 9-test CLI suite. The only compiler warning in any
worktree is the pre-existing `package.homepage is redundant with
package.documentation` manifest warning (present on master too). All six
worktrees are clean and at their stated SHAs.

Spec note used throughout (§4 Top 2): merge the two per-hardlink stats
(`inos` at old `:174` and `dest_metadata` at old `:182`) into **one**
`fs::metadata` call; dry-run must not stat for an attribute restore it will
never perform (the inode check still needs its stat, so one stat total is the
correct reading — all six branches resolve the ambiguity identically); skip
`restore_file_attributes` for `HardLink` (source `dup[0]` authoritative,
documented); keep restore for `SymLink`/`RefLink` with the
`set_permissions`-follows-symlinks note; `file_hardlinks` returns
`(bytes, files)` counting only links performed (real) / would-be-performed
(dry-run); `hardlink_deduplicate` sums those instead of `dup.len() - 1` and
the unconditional size product.

## Per-branch findings

### `perf/top2-link-accounting/qwen4-35b` (`24bf414`, `/home/john/hld-perf/top2-qwen4`)

- **Correctness vs spec:** compliant, all five clauses. One `fs::metadata`
  per hardlink (`hardlink_metadata`), reused for the `(dev,ino)` check via
  `inos_m` and for the restore. Restore metadata is an explicit `Option`
  (`None` only for `HardLink`) — the policy is encoded in the type, not a
  scattered condition. HardLink skip carries a comment explaining that
  writing the destination's old metadata would mutate the source's shared
  inode; SymLink/RefLink note that `set_permissions` follows symlinks.
  `(saved_bytes, linked_files)` increment only inside the needs-link branch,
  in both dry-run and real mode; already-linked and cross-device skips count
  zero. `hardlink_deduplicate` sums the tuples; the now-dead `inos` helper is
  removed. Bytes use the source's `metadata.len()` per link (equal to the
  destination's for content-hash duplicates). README documents both the
  accounting change and the attribute policy.
- **Test quality:** 4 new tests, all passing. `already_linked_reports_zero`
  and `rerun_after_deduplication_reports_zero` pin the new `0 B / 0 files`
  reporting (both fail on master's accounting). `dryrun_reports_would_link_counts`
  uses a *partially* pre-linked group (b linked to a; c, d not) and expects
  `2 files` + `2×len` — it would fail on master (which counts all 3 candidates'
  bytes) and verifies dry-run mutates nothing. `hardlink_run_preserves_source_attributes`
  sets distinct mtimes/modes and asserts the source's `mtime`, `mtime_nsec`,
  and mode are unchanged — fails on master (which writes the dest's metadata
  onto the shared inode). Uses std `FileTimes`/`MetadataExt`, no new deps.
- **Risks:** attribute test asserts only the source (exactly what the spec
  asks; the dest sharing the inode is checked separately via `inos`). No
  SymLink/RefLink restore test (see cross-branch). No cross-device test
  (hard in CI; documented in code comments only).
- **Verdict:** **accept** — cleanest code of the six; strongest
  mtime-precision assertion.

### `perf/top2-link-accounting/qwen3.8-flash-next` (`45a887c`, `/home/john/hld-perf/top2-qwen3.8`)

- **Correctness vs spec:** compliant. Same single-stat merge; restore guarded
  by `config.strategy != Strategy::HardLink` with a comment covering both the
  HardLink skip rationale and the `set_permissions`-follows-symlinks /
  `set_symlink_file_times`-does-not asymmetry. `(u64, usize)` return, summing
  caller, dead `inos` removed. Bytes use the **destination's**
  `link_metadata.len()` — observationally identical to the source's (duplicates
  share a content digest, hence a size), and arguably the more honest measure
  of what the replaced file occupied. README is the most complete: a dedicated
  "linking strategy and file attributes" section covering the authority rule,
  the HardLink skip, the symlink permission caveat, *and* the new accounting
  semantics including dry-run.
- **Test quality:** 5 new tests — the only branch with a dedicated
  `dryrun_skips_already_linked` (1 of 3 candidates linked → expects
  `1 file`/`len` in dry-run, inodes unchanged). `hardlink_run_keeps_source_attributes`
  sets explicit mtimes/modes and asserts on **both** paths (source keeps
  `0o600`/`1_600_000_000`; the hardlinked dest reports the same) — fails on
  master. Tests import `filetime` without adding a dev-dependency; this
  compiles and passes because `filetime` is a regular `[dependencies]` entry
  (verified by the green run), though it is implicit.
- **Risks:** implicit reliance on `filetime` being a normal dependency (fine
  today; an explicit dev-dep would be more conventional — see glimmer's
  redundant one). The `!=` guard means a future `Strategy` variant would
  silently get attribute restore (same default as master, but worth a `match`
  if variants are ever added).
- **Verdict:** **accept** — broadest test matrix and documentation.

### `perf/top2-link-accounting/inkling-2-mini` (`5a5da92`, `/home/john/hld-perf/top2-inkling`)

- **Correctness vs spec:** compliant. Single-stat merge; `!= HardLink`
  restore guard with the correct rationale comment; `(bytes, files)` with
  source-length accounting; good function-level doc comment stating the
  dry-run/single-stat reasoning; dead `inos` removed. README documents both
  the dry-run accounting semantics and an "attributes" section (authority
  rule, HardLink skip, symlink caveat).
- **Test quality:** 4 new tests, all passing. `already_linked_reports_zero`,
  `rerun_reports_zero`, and a `dryrun_reports_would_link_counts` with a
  partially pre-linked group (bar/baz linked; foo separate → `1 file`) are
  all regression-detecting. **Weakest attribute test of the six:**
  `source_attributes_unchanged_after_hardlink_run` never sets distinct
  mtimes/modes — both files get default `0o644` and near-simultaneous
  write times. The mode assertion is vacuous (equal before and after
  regardless), and the mtime assertion only catches the old bug because two
  `write_str` calls happen to differ at nanosecond granularity; it is not
  deterministic by construction. Adding explicit distinct mtimes/modes (as
  the other five do) would make it airtight.
- **Risks:** the one test guarding the headline attribute-policy change is
  not robust by design; no mtime-nsec check.
- **Verdict:** **accept** with test adjustment (implementation fully
  compliant; harden the attribute test).

### `perf/top2-link-accounting/deepseek-1214` (`9d65ff1`, `/home/john/hld-perf/top2-deepseek`)

- **Correctness vs spec:** compliant. Single-stat merge; restore moved
  *inside* each strategy match arm (SymLink/RefLink restore; HardLink does
  not, with the authority rationale as an arm comment) — semantically
  identical to the guard style and arguably the most future-proof shape (a
  new variant must be handled explicitly). `restore_file_attributes` gains a
  doc comment stating it is only for SymLink/RefLink and the symlink
  permission caveat. `(bytes, files)` with source-length accounting; dead
  `inos` removed. README documents accounting and attributes.
- **Test quality:** 4 new tests, all passing, including the **strongest
  dry-run bytes test**: `dry_run_counts_only_would_link_files` uses two
  groups with *different* content sizes (a pre-linked 100-byte pair and a
  separate 200-byte pair) and expects exactly `200 B / 1 file` — it pins
  per-link byte accounting rather than any group-product formula, and would
  fail on master. `hardlink_preserves_source_attributes` sets explicit
  modes/mtimes and asserts source `mode`/`mtime`/`mtime_nsec` unchanged
  *and* that the dest reports the source's values after linking.
  `already_linked_tree_reports_zero_saved` uses a 3-file farm.
- **Risks:** none specific; same missing SymLink/RefLink restore coverage as
  everyone else.
- **Verdict:** **accept** — strongest accounting-pinning test.

### `perf/top2-link-accounting/nemochonk-maya-m` (`264ccf3`, `/home/john/hld-perf/top2-nemochonk`)

- **Correctness vs spec:** compliant. Single-stat merge; `!= HardLink`
  guard with a correct comment; source-length accounting; dead `inos`
  removed. Two style/documentation shortfalls: the accumulator is an
  anonymous tuple (`saved.0 += metadata.len(); saved.1 += 1; … Ok(saved)`)
  where every other branch uses named counters — correct but needlessly
  opaque; and the README addition ("hardlink attributes") documents the
  attribute policy but **not** the accounting change (the spec mandates
  documenting the attribute policy, which is done, but the user-visible
  report-semantics change is undocumented here).
- **Test quality:** 4 new tests, all passing; coverage matches the spec's
  list (already-linked zero, re-run zero, dry-run would-link with a
  partially pre-linked group, source attributes preserved with explicit
  distinct modes/mtimes). Tests are inserted mid-file after `deduplication()`
  rather than appended — harmless. The attribute test asserts only the
  source (spec-conformant).
- **Risks:** readability of the tuple accumulator; undocumented accounting
  semantics for users.
- **Verdict:** **accept** with polish (named counters; one README sentence).

### `perf/top2-link-accounting/glimmer` (`4506562`, `/home/john/hld-perf/top2-glimmer`)

- **Correctness vs spec:** compliant. Single-stat merge with a clear
  comment; restore guarded by `!matches!(config.strategy, Strategy::HardLink)`
  with the fullest inline rationale (including "a new name pointing at the
  source" for symlink); source-length accounting expressed as
  `metadata.len() * linked as u64` (equivalent); dead `inos` removed. Adds
  `filetime = "0.2"` to `[dev-dependencies]` — **redundant**: `filetime` is
  already a regular dependency and qwen3.8's tests prove integration tests
  can use it without the dev-dep (harmless; Cargo unifies it). README
  documents the attribute policy but places it in the intro blurb and does
  not mention the accounting change.
- **Test quality:** 4 new tests, all passing. `hardlink_preserves_source_mtime_and_mode`
  is the strongest attribute test: explicit mtimes/modes, and asserts
  mtime *and* mode on **both** paths via `filetime` comparison.
  `dry_run_reports_would_link_counts` covers 3 distinct duplicates →
  `2 files`/`2×len` and asserts dry-run links nothing.
- **Risks:** redundant dev-dependency; accounting semantics undocumented in
  README; attribute policy buried in the intro rather than near the
  strategy/dry-run docs.
- **Verdict:** **accept** (drop the redundant dev-dep; move/extend README).

## Cross-branch comparison

All six `src/hld.rs` diffs are semantically the same change — expected, since
the spec was prescriptive. Every branch: merges the two stats into one
`fs::metadata` per hardlink reused for both the `(dev,ino)` check and the
restore; skips restore for HardLink with the source-authoritative rationale;
keeps restore for SymLink/RefLink with the follows-symlinks caveat; returns
and sums `(bytes, files)` counting only performed/would-be-performed links;
removes the dead `inos` helper; and adds regression tests for all four
spec-mandated scenarios. All six pass the full suite. No branch touches
`find_file_duplicates`, `update_cache`, or anything outside the two named
functions (plus README/docs).

**What the best implementations do that others miss:**

- *Test determinism:* qwen3.8, deepseek, nemochonk, and glimmer set explicit
  distinct mtimes/modes on source and dest, so the attribute test fails on
  master by construction. qwen4 does the same (plus an `mtime_nsec` check).
  **inkling** relies on default-permission/near-simultaneous-write accident.
- *Both-path attribute assertion:* qwen3.8 and glimmer assert the hardlinked
  dest also reports the source's mtime/mode (stronger than source-only).
- *Accounting pinning:* deepseek's two-size dry-run group and qwen4/qwen3.8/
  inkling/nemochonk's partially-pre-linked dry-run groups all fail on master's
  `metadata.len() * hardlinks.len()` / `dup.len() - 1`; glimmer's dry-run test
  (all-distinct group) passes on master's dry-run accounting for bytes/files —
  it pins the new *skip* semantics only via the already-linked test.
- *Documentation:* qwen3.8 documents all three semantic changes (authority,
  skip, accounting incl. dry-run); qwen4/inkling/deepseek document policy +
  accounting; nemochonk/glimmer document only the attribute policy.

**Common defects (all six):**

1. **No test of the kept SymLink/RefLink restore path.** The spec's "keep
   restore for SymLink/RefLink" half of the policy has zero new coverage; the
   pre-existing `symlinking` test checks link creation, not attributes. A
   future regression that drops the restore for those strategies would go
   unnoticed.
2. **No cross-device test.** All branches handle it correctly (the
   `hinode.0 == inode.0` check is untouched) and document it, but nothing
   exercises a different-device duplicate; it remains comment-only knowledge.
3. **Byte-equivalence assumption is implicit.** Using source vs destination
   length (qwen3.8 uses dest; the rest source) is only equivalent because
   duplicates share a content digest and therefore a size. No branch states
   this invariant in a comment or test.
4. Minor, branch-local: glimmer's redundant `filetime` dev-dep; nemochonk's
   tuple accumulator and missing accounting docs; qwen3.8's implicit
   `filetime`-via-normal-dependency test import.

## Consensus pick

**Build on `perf/top2-link-accounting/qwen3.8-flash-next` (`45a887c`)**, with
`qwen4-35b` (`24bf414`) as the near-equal alternative. Rationale: the six
implementations are within a hair of each other, so the pick is decided by
test matrix and documentation, not mechanics. qwen3.8 has the broadest
regression coverage (5 tests, including the only dedicated
dry-run-skips-already-linked case), asserts attribute preservation on both
paths, and its README is the only one documenting all three user-visible
semantic changes (authority rule, HardLink skip with the symlink caveat, and
the new accounting incl. dry-run). qwen4 is the cleanest code (the explicit
`Option` restore metadata is the nicest encoding of the policy) and adds the
`mtime_nsec` assertion; folding its `mtime_nsec` check and Option-style
clarity into the qwen3.8 base would produce the ideal PR. deepseek's
two-size dry-run test is the best single accounting test and should be
merged in as well. No branch needs rejection-level work.

## Required adjustments (prioritised)

1. **Harden inkling's attribute test** (only genuine test defect): set
   explicit distinct mtimes and modes on source and destination (e.g.
   `0o600`/`0o644` and mtimes `1_600_000_000` vs `1_700_000_000`) so the test
   fails on master deterministically instead of by nanosecond accident;
   optionally add the `mtime_nsec` assertion.
2. **Add one SymLink-restore test** (common gap, spec-relevant): run
   `--strategy symlink` on a duplicate pair with distinct dest attributes and
   assert the new symlink carries the dest's mtime and that the *target*
   (source) permissions were changed by the follows-symlink `set_permissions`
   — codifying the documented caveat. One test on the chosen base suffices.
3. **On the glimmer base (if used): drop the redundant `filetime`
   `[dev-dependencies]` entry** and move its README paragraph next to the
   strategy/dry-run docs, adding the accounting sentence.
4. **On the nemochonk base (if used): replace the `(u64, usize)` tuple
   accumulator with named `saved_bytes`/`linked_files` counters** and add one
   README sentence on the new report semantics.
5. **Documentation/comment nit for whichever base lands:** note in
   `file_hardlinks` that per-link byte accounting assumes duplicates share a
   size (true by content-hash grouping), so the source-vs-destination length
   choice is immaterial.
6. Optional: state the cross-device skip policy in the README accounting
   paragraph (all branches already do it in code; users currently learn about
   it only from qwen4/qwen3.8/inkling/deepseek READMEs).