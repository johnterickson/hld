# Council review (qwen3.8-flash-next) — Top 2: honest link accounting + HardLink attribute policy + single stat

Reviewer: Qwen3.8 Flash Next (`strata/qwen3.8-flash-next`). Date: 2026-12-21.
Spec: `perf-review/FINAL-PLAN.md` §4 "Top 2". Base: `master` @ `94a6ec6`.
Branches reviewed (all local): `perf/top2-link-accounting/{qwen4-35b@24bf414, qwen3.8-flash-next@45a887c, inkling-2-mini@5a5da92, deepseek-1214@9d65ff1, nemochonk-maya-m@264ccf3, glimmer@4506562}`.

Validation performed (no branch/worktree was modified):
- `git diff master...<branch>` for every branch.
- `cargo test` run in **all six** worktrees: **all green** (16–17 integration + 9 unit + 1 doctest pass; qwen3.8 has 17, the others 16).
- Differential check with binaries: master's `hld` on a duplicate pair overwrites the source's mode/mtime on the shared inode (0o600 + newer mtime stamped onto the source) and a re-run falsely reports "13 B saved in the deduplication of 1 files"; a new-policy binary preserves 0o644 + original mtime, reports 0 B/0 files on re-runs and already-linked trees, and reports would-link counts on mixed dry-runs. So the new tests are genuinely discriminating against master for the core cases, and the policy damage the change fixes is real.
- Compile-risk check: `Strategy` derives `PartialEq` (`src/strategy.rs:4`), and `fn inos` had exactly one caller (master `src/hld.rs:174`) — removing it (all six do) is safe; `filetime` is in `[dependencies]` (`Cargo.toml:24`), so tests can use it without a dev-dependency entry.

## Per-branch findings

### perf/top2-link-accounting/qwen4-35b (24bf414)
- **Correctness vs spec:** fully compliant. Single `fs::metadata` per candidate (`src/hld.rs:193`), inode via `inos_m`, `fn inos` removed. Attribute policy expressed as `Option` (`:213`, restore only at `:223` for SymLink/RefLink). `file_hardlinks` returns `(bytes, files)` (`:182`, `:237`); already-linked and cross-device skips count zero; dry-run counts would-links; dry-run never stats for a restore. Source attributes made authoritative; documented in code and README (clear "link attributes" section). Bytes-per-link uses the source's `metadata.len()` (`:226`).
- **Test quality:** 4 new tests mapping 1:1 onto the four spec test cases (`already_linked_reports_zero`, `rerun_after_deduplication_reports_zero`, `dryrun_reports_would_link_counts` — mixed group with one already-linked member, `hardlink_run_preserves_source_attributes`). All discriminate against master. Uses std `FileTimes` (no extra dep).
- **Risks:** attribute test uses `SystemTime::now() - 3600s` vs `now`; safe on ns-granular filesystems but less deterministic than fixed-epoch timestamps used by peers. Byte-per-link from source length (peer-conventional).
- **Verdict: accept.**

### perf/top2-link-accounting/qwen3.8-flash-next (45a887c) *(own branch — declared conflict of interest)*
- **Correctness vs spec:** fully compliant and structurally the modal implementation: single stat per candidate (`src/hld.rs:187`), `inos_m`, `fn inos` removed, `if config.strategy != Strategy::HardLink` gate (`:211-213`), `(u64, usize)` returns (`:177`, `:226`), honest dry-run counts, README documents both the accounting and the attribute policy including the `set_permissions`-follows-symlinks caveat. One deviation: bytes-per-link uses the **replaced file's** `link_metadata.len()` (`:215`) while the other five use the source's length. For true digest-equal groups the values are identical; it differs only under a post-scan modification, where counting the freed copy is defensible — but it is 1-vs-5 convention divergence.
- **Test quality:** strongest suite — 5 tests: already-linked 3-file tree, re-run, **pure** dry-run (3 unlinked files → 2), **mixed** dry-run (already-linked member → 1), and attribute test with fixed epoch mtimes (1.6e9/1.7e9) and 0o600/0o644 modes asserting the shared-inode semantics from **both** names. All deterministic and discriminating.
- **Risks:** the byte-convention divergence above; no risk otherwise.
- **Verdict: accept.**

### perf/top2-link-accounting/inkling-2-mini (5a5da92)
- **Correctness vs spec:** compliant. Single stat (`src/hld.rs:188`), gate `!= HardLink` (`:210-212`), tuple returns (`:182`, `:225`), skips count zero. Best README phrasing of dup[0] determinism ("first occurrence in the glob order, caches included") and explicit `set_permissions` caveat.
- **Test quality:** all 4 spec cases present; dry-run test uses a mixed group (good). The attribute test is the weakest in the set: it never sets distinct permissions or timestamps, relying on `alpha` and `beta` being written a few nanoseconds apart, and its mode assertion compares default 0o644 to default 0o644. It does discriminate on ns-granular filesystems (master writes beta's newer mtime onto the shared inode) but is fragile and would silently pass on coarse-timestamp filesystems.
- **Risks:** potential test flakiness/weak discrimination above; source `metadata.len()` convention; `saved`/`files` naming terse.
- **Verdict: accept** (with test hardening required).

### perf/top2-link-accounting/deepseek-1214 (9d65ff1)
- **Correctness vs spec:** compliant; the policy is encoded structurally — `restore_file_attributes` appears only in the SymLink and RefLink match arms (`src/hld.rs:197`, `:206`) with the HardLink arm containing a comment (`:199-202`), so a HardLink restore is not merely skipped but unrepresentable. Single stat (`:183`), honest returns (`:174`, `:221`), README documents both accounting and attributes with caveat. Uses `filetime` in tests without adding a dev-dep — correct, since `[dependencies]` are available to test targets.
- **Test quality:** strong. Dry-run test is the most discriminating: **two separate groups** (one already-linked pair that must contribute 0, one linkable pair that must contribute exactly its own byte count) — pins both the file count and the byte total. Attribute test: fixed epoch mtimes, distinct modes, asserts source **and** destination views after the run. Already-linked and re-run cases covered.
- **Risks:** duplicated restore call across two match arms (minor repetition). No pure 3-file dry-run case, though the 2-group test covers the semantics.
- **Verdict: accept.**

### perf/top2-link-accounting/nemochonk-maya-m (264ccf3)
- **Correctness vs spec:** compliant behavior: single stat (`src/hld.rs:176`), `!= HardLink` gate (`:195-197`), honest counts (`:171`, `saved.0/.1` at `:199-200`). But the thinnest documentation: no doc comment on `file_hardlinks` explaining the new `(bytes, files)` contract, and the README documents the attribute policy but **not** the honest accounting semantics.
- **Test quality:** all 4 spec cases covered. Attribute test uses fixed epochs and distinct modes with a discriminating orientation (destination mtime *older* than source's, so master would move source mtime backward). Asserts only the source view. Tests inserted mid-file (cosmetic).
- **Risks:** readability (`saved = (0u64, 0usize)` tuple accumulator); documentation gaps could let a later refactor undo the policy.
- **Verdict: accept** (with documentation tightening required).

### perf/top2-link-accounting/glimmer (4506562)
- **Correctness vs spec:** behavior compliant: single stat (`src/hld.rs:180`), `!matches!` gate (`:206-208`), honest returns aggregated at the end as `metadata.len() * linked` (`:223` — equivalent to per-link accumulation for source-length accounting). Scope creep: adds `filetime = "0.2"` to `[dev-dependencies]` in `Cargo.toml` although `filetime` is already in `[dependencies]` (redundant; the change is outside the "src/hld.rs + tests only" scope but harmless). README documents the attribute policy (placed in the intro rather than near dry-run/strategy docs) but **not** the honest accounting semantics.
- **Test quality:** attribute test is good (fixed `FileTime`s, distinct 0o640/0o600 modes, asserts the shared inode through **both** names). Already-linked and re-run tests fine. **Main gap:** `dry_run_reports_would_link_counts` uses three *unlinked* files — that exact output (2 files, 2×len bytes) is also produced by master, so the test does not pin the spec's "dry-run counts only *would-be-performed* links / already-linked members count zero" rule. It is the only branch whose dry-run test is non-discriminating.
- **Risks:** the dry-run gap is the real defect: a regression that counts candidates instead of would-links in dry-run mode would keep glimmer's suite green.
- **Verdict: needs-work** (single-test fix; the src change itself is acceptable).

## Cross-branch comparison

**Convergence (the consensus shape).** All six independently landed the same architecture: exactly one `fs::metadata` per candidate serving both the inode classification and (when needed) the attribute restore; `fn inos` deleted; `file_hardlinks -> Result<(u64, usize)>` summed in `hardlink_deduplicate` in place of `dup.len() - 1` and the unconditional product; already-linked and cross-device skips count zero in real and dry runs; HardLink restore skipped with the source authoritative, SymLink/RefLink restore kept, `set_permissions`-follows-symlinks caveat documented. This is a strong consensus signal: nobody misread the critique-corrected spec, and all six suites pass.

**What the best do that others miss.**
- qwen3.8 and deepseek use **fixed-epoch timestamps** in attribute tests (deterministic), while qwen4 uses relative `SystemTime` and inkling relies on write-order nanosecond drift.
- deepseek pins dry-run skip accounting with a **two-group fixture** (already-linked pair contributes exactly zero bytes, not just zero files); qwen3.8 covers pure and mixed dry-runs separately.
- deepseek, qwen3.8 and glimmer assert the shared inode's attributes from the **destination name too**, verifying the whole point of the policy (the replaced file now shows the source's 0o600/mtime), not just that dup[0] is untouched.
- deepseek makes a HardLink restore structurally impossible (per-arm restore) rather than runtime-gated.

**Common defects (all or most branches).**
1. No branch tests cross-device skip accounting with an actual second device (portability problem — acceptable, but it should be recorded as an untested spec case).
2. No new test asserts the kept half of the policy: SymLink/RefLink **attribute restore still happening** (the existing `symlinking` test only checks the link target, not timestamps/mode).
3. Byte-per-link convention diverges: 5 branches use the source's `metadata.len()`, qwen3.8 uses the replaced file's length; no test can tell them apart for digest-equal groups.
4. Two branches (nemochonk, glimmer) document the attribute policy but omit the honest-accounting semantics from the README.

## Consensus pick

**`perf/top2-link-accounting/qwen3.8-flash-next` (45a887c)** is closest to consensus: its `src/hld.rs` is structurally identical to the modal implementation shared by all six (`src/hld.rs:177-226`), and its test suite is the most complete and deterministic (pure + mixed dry-run, already-linked tree, fixed-epoch attribute assertions from both names). Disclosure: this is my own branch; the pick rests only on the objective gaps listed above (test breadth and determinism), and **qwen4-35b and deepseek-1214 are equally acceptable foundations** — qwen4 with zero deviations and deepseek with the most robust policy encoding and dry-run test. If the council wants the policy encoded structurally rather than by a `strategy !=` gate, build on deepseek instead and port qwen3.8's pure/mixed dry-run pair.

## Required adjustments (prioritised)

1. **glimmer:** rewrite `dry_run_reports_would_link_counts` to include an already-linked member in the group (e.g. hardlink one of three files to the source) so the expected count/bytes differ from master's candidate-counting; the current test passes unchanged on master.
2. **All branches:** add one integration test asserting SymLink strategy **restores** destination mtime/mode on the new inode (e.g. fixed-epoch timestamps before a `--strategy symlink` run) — the kept half of the attribute policy is currently untested everywhere.
3. **Consensus merge:** settle the byte-per-link convention — recommend the source's `metadata.len()` (5/6 majority, matches the function's existing `metadata` variable) or explicitly document the replaced-file interpretation; state the choice in `file_hardlinks`' doc comment.
4. **inkling:** harden `source_attributes_unchanged_after_hardlink_run` — set explicit distinct modes (0o644 vs 0o600) and fixed-epoch mtimes instead of relying on write-order nanosecond drift.
5. **glimmer:** drop the redundant `filetime` dev-dependency from `Cargo.toml` (it is already in `[dependencies]` at `Cargo.toml:24`).
6. **nemochonk:** add the `(bytes, files)` contract doc comment to `file_hardlinks` and an accounting paragraph to the README (currently attribute-only).
7. **qwen4:** prefer fixed-epoch mtimes in `hardlink_run_preserves_source_attributes` for determinism.
8. **Record in the landing PR:** cross-device skip counting remains untested by any branch (single-device fixtures); note it as a known-untested spec case rather than silently omitting it.
