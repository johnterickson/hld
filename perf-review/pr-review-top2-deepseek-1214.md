# Top 2 PR review — honest link accounting + HardLink attribute policy + single stat

Model: `project-maya/deepseek-1214-maya-xs`. Change: Top 2 (`src/hld.rs`
`hardlink_deduplicate` / `file_hardlinks` only). Date: 2026-12-21. Base:
`master` @ `94a6ec6`. All six implementations are local branches; no
branch/worktree, source file, or existing `perf-review` file was modified by
this review. Pushes to `johnterickson` were not attempted.

Spec used (§4 Top 2): merge the two per-hardlink stats (`inos` at old `:174`
and `dest_metadata` at old `:182`) into one `fs::metadata` call; dry-run must
not stat for an attribute restore it will never perform (the inode check still
needs its stat, so one stat total is the correct reading); skip
`restore_file_attributes` for `HardLink` (source `dup[0]` authoritative,
documented); keep restore for `SymLink`/`RefLink` with the
`set_permissions`-follows-symlinks note; `file_hardlinks` returns
`(bytes, files)` counting only links performed (real) / would-be-performed
(dry-run); `hardlink_deduplicate` sums those instead of `dup.len() - 1` and
the unconditional size product.

Validation: `cargo test` was run in **all six** worktrees and passed in every
one, with no skips. Integration-suite counts: qwen4 16, qwen3.8 17, inkling
16, deepseek 16, nemochonk 16, glimmer 16; each run also passed the 1-test
unit suite and the 9-test CLI suite. All six worktrees are clean and at their
stated SHAs. The only compiler warning is the pre-existing
`package.homepage is redundant with package.documentation` manifest warning
(present on master too). Differential master-vs-branch runs were not repeated
here; discrimination claims below are by inspection against master's old
accounting/policy code.

## Per-branch findings

### `perf/top2-link-accounting/qwen4-35b` (`24bf414`, `/home/john/hld-perf/top2-qwen4`)

- **Correctness vs spec:** compliant, all clauses. One `fs::metadata` per
  candidate (`src/hld.rs:193`), reused for the `(dev,ino)` check via `inos_m`
  and for the restore. Restore metadata is an explicit `Option` (`None` only
  for `HardLink`, `:213`), so the policy is encoded in the type rather than a
  scattered condition; restore runs only for SymLink/RefLink (`:223`).
  `file_hardlinks` returns `(u64, usize)` (`:182`, `:237`); `saved_bytes` and
  `linked_files` increment only inside the needs-link branch (`:226` and the
  following line), in both dry-run and real mode; already-linked and
  cross-device skips count zero. `hardlink_deduplicate` sums the tuples
  (`:157-160`); the now-dead `inos` helper is removed. Bytes use the source's
  `metadata.len()` per link. README documents both the accounting change and
  the attribute policy, including the `set_permissions`-follows-symlinks
  caveat.
- **Test quality:** 4 new tests, all passing. `already_linked_reports_zero`
  and `rerun_after_deduplication_reports_zero` pin the new `0 B / 0 files`
  reporting (both conflict with master's old accounting). `dryrun_reports_would_link_counts`
  uses a partially pre-linked group (b hardlinked to a; c, d not) and expects
  `2 files` + `2×len` — it would fail on master (which counts all candidates).
  `hardlink_run_preserves_source_attributes` sets distinct modes (0o644/0o600)
  and distinct relative timestamps, and asserts the source's `mtime`,
  `mtime_nsec`, and mode are unchanged. Uses std `FileTimes`/`MetadataExt`, no
  new dependencies.
- **Risks:** attribute test asserts only the source view (the destination
  sharing the inode is checked separately via `inos`); relative `SystemTime`
  timestamps are less deterministic than fixed epochs used by peers; no
  SymLink/RefLink restore test; no cross-device test.
- **Verdict:** **accept** — cleanest code of the six; strongest mtime-precision
  assertion.

### `perf/top2-link-accounting/qwen3.8-flash-next` (`45a887c`, `/home/john/hld-perf/top2-qwen3.8`)

- **Correctness vs spec:** compliant and structurally the modal implementation.
  One stat per candidate (`src/hld.rs:187`), reused for classification and
  restore; `inos_m`; `fn inos` removed. Attribute policy is a runtime gate
  `if config.strategy != Strategy::HardLink` (`:211`) with restore at `:212`;
  inline comment correctly notes that `set_symlink_file_times` does not follow
  symlinks while `set_permissions` does. Returns `(u64, usize)` (`:177`,
  `:226`); honest dry-run counts; `hardlink_deduplicate` sums tuples
  (`:157-160`). README documents the accounting change, the attribute policy
  (authority rule, HardLink skip, SymLink/RefLink restore, symlink-permission
  caveat), and the strategies. One deviation from the other five: bytes-per-link
  uses the replaced file's `link_metadata.len()` (`:215`) instead of the
  source's `metadata.len()`. For digest-equal groups the values are identical;
  it differs only under a post-scan modification, where counting the freed copy
  is defensible — a 1-vs-5 convention divergence, not a correctness defect.
- **Test quality:** strongest suite — 5 tests, all passing: already-linked
  3-file tree (`no_saving_for_already_linked_files`), re-run
  (`re_run_reports_no_saving`), **pure** dry-run (3 unlinked files → 2,
  `dryrun_reports_would_be_linked`), **mixed** dry-run (already-linked member
  → 1, `dryrun_skips_already_linked`), and attribute test with fixed epoch
  mtimes (1.6e9/1.7e9) and 0o600/0o644 modes asserting the shared-inode
  semantics from **both** names (`hardlink_run_keeps_source_attributes`). All
  deterministic. The pure dry-run test is a baseline sanity check that also
  passes on master; the mixed dry-run test is discriminating.
- **Risks:** byte-convention divergence above; pure dry-run test is
  non-discriminating; no SymLink/RefLink restore test; no cross-device test.
- **Verdict:** **accept.**

### `perf/top2-link-accounting/inkling-2-mini` (`5a5da92`, `/home/john/hld-perf/top2-inkling`)

- **Correctness vs spec:** compliant. Single stat per candidate (`src/hld.rs:188`),
  reused for the inode check and restore; `inos_m`; `fn inos` removed. Gate
  `if config.strategy != Strategy::HardLink` (`:210`) with restore at `:211`;
  inline comment explains the shared-inode mutation risk and the
  follows-symlink caveat. Returns `(u64, usize)` (`:182`, `:225`); honest
  counts; `hardlink_deduplicate` sums tuples (`:157-160`). README is thorough
  and has the best `dup[0]` determinism phrasing ("first occurrence in the
  glob order, caches included") plus the explicit `set_permissions` caveat.
  Commit message ("Merge per-link stats and report honest link accounting")
  omits the HardLink attribute policy (minor).
- **Test quality:** 4 tests, all passing: `already_linked_reports_zero`,
  `rerun_reports_zero`, `dryrun_reports_would_link_counts` (mixed group → 1
  file, discriminating), and `source_attributes_unchanged_after_hardlink_run`.
  The attribute test is the weakest in the set: it never sets distinct
  permissions or timestamps, relying on `alpha` and `beta` being written a few
  nanoseconds apart, and its mode assertion compares default 0o644 to default
  0o644. It can discriminate on ns-granular filesystems (master writes beta's
  newer mtime onto the shared inode) but is fragile and would silently pass on
  coarse-timestamp filesystems or if the two mtimes coincide. It also asserts
  only the source view.
- **Risks:** fragile/non-deterministic attribute test above; source
  `metadata.len()` convention; terse `saved`/`files` naming.
- **Verdict:** **needs-work** — harden the attribute test (explicit distinct
  mtime/mode values, mirror qwen4/qwen3.8); optionally mention the attribute
  policy in the commit message. Implementation itself is acceptable.

### `perf/top2-link-accounting/deepseek-1214` (`9d65ff1`, `/home/john/hld-perf/top2-deepseek`) *(own branch — declared conflict of interest)*

- **Correctness vs spec:** compliant; the policy is encoded structurally —
  `restore_file_attributes` appears only in the SymLink arm (`src/hld.rs:197`)
  and the RefLink arm (`:206`); the HardLink arm (`:199-202`) contains a
  comment and no restore call, so a HardLink restore is not merely skipped but
  unrepresentable. Single stat per candidate (`:183`), reused for the inode
  comparison and restore. Returns `(u64, usize)` (`:174`, `:221`); honest
  counts (`:210` and following line); `hardlink_deduplicate` sums tuples
  (`:157-160`); `fn inos` removed; `restore_file_attributes` doc comment
  updated. README documents both accounting and attributes with the
  symlink-permission caveat. Bytes use source `metadata.len()`.
- **Test quality:** strong — 4 tests, all passing. Dry-run test is the most
  discriminating accounting test: **two separate groups** (one already-linked
  pair that must contribute 0 bytes/files, one linkable pair that must
  contribute exactly its own byte count and 1 file) — pins both the file count
  and the byte total (`dry_run_counts_only_would_link_files`). Attribute test
  uses fixed epoch mtimes (1.0e9/1.5e9) and distinct modes (0o600/0o644) and
  asserts source mode/mtime/nsec unchanged **and** destination mode/mtime match
  the source (`hardlink_preserves_source_attributes`). Already-linked tree and
  re-run cases covered.
- **Risks:** duplicated restore call across two match arms (minor repetition);
  no pure 3-file dry-run baseline; destination `mtime_nsec` not asserted
  (minor); no SymLink/RefLink restore test; no cross-device test.
- **Verdict:** **accept** — strongest accounting-pinning test and most robust
  policy encoding.

### `perf/top2-link-accounting/nemochonk-maya-m` (`264ccf3`, `/home/john/hld-perf/top2-nemochonk`)

- **Correctness vs spec:** compliant behavior. Single stat per candidate
  (`src/hld.rs:176`), reused for classification and restore; `inos_m`; `fn
  inos` removed. Gate `if config.strategy != Strategy::HardLink` (`:195`) with
  restore at `:196`. Tuple accumulator `saved = (0_u64, 0_usize)` (`:174`),
  incremented at `:199-200`; returns `(u64, usize)` (`:171`, `:207`);
  `hardlink_deduplicate` sums tuples (`:157-160`). Bytes use source
  `metadata.len()`. Documentation is the thinnest: README documents the
  attribute policy but **not** the honest accounting semantics, and there is no
  doc comment on `file_hardlinks` explaining the new `(bytes, files)` contract.
- **Test quality:** all 4 spec cases covered, all passing:
  `already_linked_files_report_no_savings`, `rerun_reports_no_savings`,
  `dryrun_counts_only_links_that_would_be_performed` (mixed group → 1 file,
  discriminating), and `hardlink_preserves_source_attributes` (fixed epochs
  source 1.6e9/mode 0o644, destination 1.5e9/mode 0o600 — destination older
  than source, so master would move source mtime backward; asserts source
  mtime/mode unchanged and `inos` equal). Tests inserted mid-file (cosmetic).
  Attribute test asserts only the source view, though `inos` equality implies
  the destination shares the source inode.
- **Risks:** documentation gaps could let a later refactor undo the policy;
  tuple accumulator is less readable than named counters; no direct destination
  attribute assertion; no SymLink/RefLink restore test; no cross-device test.
- **Verdict:** **accept** (with documentation tightening required).

### `perf/top2-link-accounting/glimmer` (`4506562`, `/home/john/hld-perf/top2-glimmer`)

- **Correctness vs spec:** behavior compliant. Single stat per candidate
  (`src/hld.rs:180`), reused for classification and restore; `inos_m`; `fn
  inos` removed. Gate `if !matches!(config.strategy, Strategy::HardLink)`
  (`:206`) with restore at `:207`; `linked` counter (`:210`); returns
  `(metadata.len() * linked as u64, linked)` (`:223`) — equivalent to per-link
  source-length accumulation. `hardlink_deduplicate` sums tuples (`:157-160`).
  Bytes use source `metadata.len()`. README documents the attribute policy
  (placed in the intro rather than near dry-run/strategy docs) but **not** the
  honest accounting semantics. Scope creep: adds `filetime = "0.2"` to
  `[dev-dependencies]` in `Cargo.toml` although `filetime` is already in
  `[dependencies]` (`Cargo.toml:24`) — redundant, harmless, but outside the
  stated src/tests scope.
- **Test quality:** attribute test is good (fixed `FileTime`s 1e6/2e6, distinct
  0o640/0o600 modes, asserts the shared inode through **both** names,
  `hardlink_preserves_source_mtime_and_mode`). Already-linked and re-run tests
  are fine. **Main gap:** `dry_run_reports_would_link_counts` uses three
  *unlinked* files; that exact output (2 files, 2×len bytes) is also produced
  by master, so the test does not pin the spec's "dry-run counts only
  would-be-performed links / already-linked members count zero" rule. It is
  the only branch whose dry-run test is non-discriminating, and glimmer has no
  dry-run-over-pre-linked-tree coverage.
- **Risks:** the dry-run gap is the real defect: a regression that counts
  candidates instead of would-links in dry-run mode would keep glimmer's suite
  green. Also redundant dev-dependency and README accounting omission; no
  SymLink/RefLink restore test; no cross-device test.
- **Verdict:** **needs-work** — rewrite the dry-run test to include an
  already-linked member, drop the redundant dev-dependency, and add the
  accounting sentence to README. The src change itself is acceptable.

## Cross-branch comparison

**Convergence (the consensus shape).** All six independently landed the same
architecture: exactly one `fs::metadata` per candidate serving both the inode
classification and (when needed) the attribute restore; `fn inos` deleted;
`file_hardlinks -> Result<(u64, usize)>` summed in `hardlink_deduplicate` in
place of `dup.len() - 1` and the unconditional product; already-linked and
cross-device skips count zero in real and dry runs; HardLink restore skipped
with the source authoritative, SymLink/RefLink restore kept, and the
`set_permissions`-follows-symlinks caveat documented. All six suites pass.

**What the best implementation does that others miss.**
- qwen3.8 has the broadest regression coverage (5 tests) and the only dedicated
  **dry-run over a pre-linked tree** case (`dryrun_skips_already_linked`), plus
  fixed-epoch attribute assertions from both names; its README documents all
  three user-visible semantic changes (authority rule, HardLink skip with the
  symlink caveat, and the new accounting incl. dry-run).
- deepseek encodes the policy **structurally** (restore only in the SymLink and
  RefLink match arms; HardLink restore unrepresentable) rather than by a
  runtime `strategy !=` gate, and its dry-run test is the strongest single
  accounting fixture: two groups pinning both the byte total and the file count.
- qwen4 encodes the restore metadata as an explicit `Option` (policy in the
  type) and adds the `mtime_nsec` assertion; cleanest diff with no Cargo change.
- glimmer asserts the shared-inode attributes from both names with fixed epochs
  (strong attribute test), but its dry-run test is non-discriminating.
- nemochonk uses a discriminating orientation (destination older than source)
  in its attribute test, but its documentation is the thinnest.
- inkling has the best README `dup[0]` determinism phrasing, but its attribute
  test is the weakest.

**Common defects (shared by all or most branches, none blocking except the two
test defects above).**
1. No branch exercises a **cross-device** skip on-disk; the zero-count behaviour
   for that skip is only implicitly covered by already-linked + dry-run tests.
   Spec explicitly says cross-device skips count zero — record as an untested
   spec case.
2. No branch tests the **kept half** of the attribute policy: SymLink/RefLink
   restore still happening after the change. The pre-existing `symlinking` test
   only checks the link target, not timestamps/mode.
3. None of the attribute tests cover **atime**; old restore also restored atime,
   so a regression there would slip through.
4. Byte-per-link convention diverges: 5 branches use source `metadata.len()`,
   qwen3.8 uses the replaced file's `link_metadata.len()`; equivalent for
   digest-equal duplicates, and no README calls out the choice.
5. nemochonk and glimmer READMEs document the attribute policy but omit the
   honest-accounting semantics; nemochonk also lacks the `(bytes, files)`
   contract doc comment.
6. glimmer adds a redundant `filetime` dev-dependency (scope creep).
7. inkling's attribute test is fragile/non-deterministic; glimmer's dry-run test
   passes unchanged on master.

## Consensus pick

**`perf/top2-link-accounting/qwen3.8-flash-next` (`45a887c`)** is closest to
consensus and best to build on. Rationale: its `src/hld.rs` is structurally
identical to the modal implementation shared by all six (single stat, gate,
tuple returns summed in `hardlink_deduplicate`), and its test suite is the most
complete and deterministic (5 tests: pure + mixed dry-run, already-linked
tree, fixed-epoch attribute assertions from both names). Its README is the only
one documenting all three semantic changes, and its diff has no Cargo.toml
changes. The one deviation is the byte-per-link convention (destination length
vs source length); it is equivalent for digest-equal groups and should be
settled explicitly in the merge.

Runner-up: **`deepseek-1214` (`9d65ff1`)** — strongest policy encoding (per-arm
restore makes HardLink restore unrepresentable) and strongest single accounting
test (two-group dry-run pinning bytes + files); if the council prefers the
policy encoded structurally rather than by a `strategy !=` gate, build on
deepseek and port qwen3.8's pure/mixed dry-run pair. Disclosure: deepseek is my
own branch; the pick rests only on the objective gaps above.

Near-equal: **`qwen4-35b` (`24bf414`)** — cleanest code (explicit `Option`
restore metadata) and `mtime_nsec` assertion; folding its Option-style clarity
and nsec check into the qwen3.8 base would produce the ideal PR.

Not picked: **inkling-2-mini** (needs-work on the weak attribute test + commit
message); **nemochonk-maya-m** (solid behavior; thin documentation); **glimmer**
(solid behavior; non-discriminating dry-run test, redundant dev-dep, README
accounting gap). No branch needs rejection-level work.

## Required adjustments (prioritised, concrete)

1. **Inkling (needs-work → accept)** — rewrite
   `source_attributes_unchanged_after_hardlink_run` to set explicit distinct
   permissions (e.g. 0o644 vs 0o600) and fixed-epoch mtimes (e.g.
   `1_600_000_000` vs `1_700_000_000`) on source and destination, assert the
   source's mtime/mode unchanged and the destination shares the source's
   attributes; optionally mention the HardLink attribute policy in the commit
   message. Do not merge as-is.
2. **Glimmer (needs-work → accept)** — rewrite `dry_run_reports_would_link_counts`
   to include an already-linked member in the group (e.g. hardlink one of three
   files to the source) so the expected count/bytes differ from master's
   candidate-counting; drop the redundant `filetime = "0.2"` from
   `[dev-dependencies]` (already in `[dependencies]` at `Cargo.toml:24`); add
   a README paragraph documenting the honest accounting semantics.
3. **All branches (common gap, spec-relevant)** — add one integration test
   asserting SymLink strategy **restores** destination attributes on the new
   symlink after the policy change (fixed-epoch dest attributes before a
   `--strategy symlink` run; assert the new symlink carries the dest's mtime
   and that the *target* permissions were changed by the follows-symlink
   `set_permissions` — codifying the documented caveat). One test on the chosen
   base suffices; ideally cover RefLink too.
4. **Consensus merge (byte-per-link convention)** — settle it explicitly:
   recommend the source's `metadata.len()` (5/6 majority, matches the function's
   existing `metadata` variable) or document the replaced-file interpretation;
   state the choice in `file_hardlinks`' doc comment. If building on qwen3.8,
   align its `link_metadata.len()` to source length or document the deviation.
5. **Nemochonk (documentation)** — add the `(bytes, files)` contract doc comment
   to `file_hardlinks` and an accounting paragraph to README; optionally replace
   the `(u64, usize)` tuple accumulator with named `saved_bytes`/`linked_files`
   counters.
6. **Qwen4 (minor determinism)** — prefer fixed-epoch timestamps in
   `hardlink_run_preserves_source_attributes` instead of relative `SystemTime`;
   current test is safe on ns-granular filesystems.
7. **Record in the landing PR** — cross-device skip counting remains untested
   by any branch (single-device fixtures); note it as a known-untested spec case
   rather than silently omitting it.
8. **Optional (not blocking)** — add one explicit atime assertion in the
   HardLink attribute test and a dedicated cross-device fixture if the harness
   ever gains a second device. Do not expand scope beyond the spec.
