# Top 2 review — Honest link accounting + HardLink attribute policy + single stat (council: inkling-2-mini; 2026-12-21)

Scope: combined review of the six local `perf/top2-link-accounting/*` branches
(base `master` @ 94a6ec6, single commit each). All branches
`cargo test` clean in-worktree (16–17 tests passed each; base suite is 12).
Local branches were reviewed only — pushes to the origin were not attempted.

Spec (FINAL-PLAN.md §4 Top 2):
- Merge the `:174` (`inos()`) and `:182` (`dest_metadata`) stats into **one** `fs::metadata` call per hardlink.
- For `HardLink`, skip `restore_file_attributes` — the source (`dup[0]`) is authoritative; document this in code/README. Keep restore for `SymLink`/`RefLink` (new inode), noting `set_permissions` follows symlinks.
- `file_hardlinks` returns `(bytes, files)` counting only links actually performed (real run) or that would be performed (dry-run); already-linked and cross-device skips count zero. `hardlink_deduplicate` sums those returns (no `dup.len() - 1`, no unconditional `:201` product).
- Tests: already-linked tree reports 0 saved; re-run reports 0; dry-run reports would-link counts; `dup[0]` mtime/mode unchanged after a real HardLink run.

## Per-branch findings

### qwen4-35b — 24bf414 (`perf/top2-link-accounting/qwen4-35b`, worktree `/home/john/hld-perf/top2-qwen4`)

Correctness vs spec: PASS. One `fs::metadata` per candidate reused for the inode/device check and (for non-HardLink strategies) the restore; HardLink skips restore explicitly with an inline comment; `file_hardlinks` returns `(bytes, files)` where `bytes = metadata.len()` (source len) per would/performed link and `files` counts only non-skipped candidates; `hardlink_deduplicate` sums both. Dry-run never stats for a restore it will never do beyond the one classification stat (required for the inode check). Attributes documented in code and README, including the `set_permissions`-follows-symlinks caveat. Removed the now-unused `inos()` helper.
Test quality: 4 new tests (16 total). `hardlink_run_preserves_source_attributes` sets *distinct* mtime/mode on both files (old mtime one hour back, 0o644 vs 0o600) and asserts mtime + mtime_nsec + mode unchanged on the source and that the two paths share an inode — would fail against the old code. `dryrun_reports_would_link_counts` mixes an already-linked pair with two candidates and asserts 2 files / 2×len bytes. `rerun_after_deduplication_reports_zero` and `already_linked_reports_zero` cover the remaining spec cases. Robust.
Risks: low. None beyond the shared-inode invariant (fully test-covered).
Verdict: **accept**.

### qwen3.8-flash-next — 45a887c (`perf/top2-link-accounting/qwen3.8-flash-next`, worktree `/home/john/hld-perf/top2-qwen3.8`)

Correctness vs spec: PASS. Same single-stat structure; restore kept for `SymLink | RefLink` with an accurate comment (notes `set_symlink_file_times` does not follow symlinks). Accounting sums per-link returns; `saved_bytes` uses the candidate's `link_metadata.len()` (equal to the source's for digest-equal duplicates — not identical to qwen4's source-len choice, but equivalent in practice). `hardlink_deduplicate` sums both returns. Removed the unused `inos()` helper.
Test quality: 5 new tests (17 total) — the most of the six. Includes both a plain dry-run case (`dryrun_reports_would_be_linked`) and a dry-run over a tree with a pre-linked pair (`dryrun_skips_already_linked`). Attribute test sets distinct mtimes (1_600_000_000 vs 1_700_000_000) and modes (0o600 vs 0o644). README documents the strategy/attributes policy and the honest-accounting change.
Risks: low. `filetime::FileTime` is used in tests but `filetime` is already a normal dependency — no Cargo.toml change needed, none made. Doc wording in README ("first file found … becomes the target of all the other links") is accurate.
Verdict: **accept**.

### inkling-2-mini — 5a5da92 (`perf/top2-link-accounting/inkling-2-mini`, worktree `/home/john/hld-perf/top2-inkling`)

Correctness vs spec: PASS. Single per-candidate stat reused for the inode check and (non-HardLink) restore; HardLink branch skips restore with an inline comment; `file_hardlinks` returns source-len × count for performed/would-perform links; `hardlink_deduplicate` sums both; removed the unused `inos()`. README documents both the dry-run accounting and the attribute policy, including the symlink-permissions caveat.
Test quality: 4 new tests (16 total) — but `source_attributes_unchanged_after_hardlink_run` is the weakest of the six: it records the source's mtime/mode *before* the run and captures no distinct values — the two files are created back-to-back with default modes (0o644). The only real guard is the natural mtime difference between alpha.txt and beta.txt, which is very likely (sequential writes) but not guaranteed, and the mode assertion compares 0o644-to-0o644 (i.e., would not catch the old code restoring beta's mode — it is non-discriminating). The other three tests (already-linked, re-run, dry-run with a pre-linked pair) are solid.
Risks: the weak attribute test would let a regression in the HardLink skip slip through; the commit message ("Merge per-link stats and report honest link accounting") does not mention the attribute policy even though the change includes it.
Verdict: **needs-work** — strengthen the attribute test (explicit distinct mtime/mode values, mirror qwen4/qwen3.8); optionally widen the commit message.

### deepseek-1214 — 9d65ff1 (`perf/top2-link-accounting/deepseek-1214`, worktree `/home/john/hld-perf/top2-deepseek`)

Correctness vs spec: PASS. Single stat per candidate; restore for non-HardLink via match arms (SymLink and RefLink each restore); HardLink skips restore inline with an inline comment; `file_hardlinks` returns source-len × count / link count; `hardlink_deduplicate` sums both; removed the unused `inos()`. README documents the dry-run accounting and attribute policy (minor imprecision: describes a symlink as "a new inode (or a symlink)"). The dropped `inos()` removal is clean.
Test quality: 4 new tests (16 total). `dry_run_counts_only_would_link_files` deliberately separates a pre-linked pair from an unlinked pair in the same group-search (different content per pair — a good distinction). `hardlink_preserves_source_attributes` sets distinct explicit mtimes (1_000_000_000 vs 1_500_000_000) and modes (0o600 vs 0o644) and asserts source and dest both end with the source's mode/mtime. `rerun_reports_zero_saved` and `already_linked_tree_reports_zero_saved` cover the remaining spec cases.
Risks: low.
Verdict: **accept**.

### nemochonk-maya-m — 264ccf3 (`perf/top2-link-accounting/nemochonk-maya-m`, worktree `/home/john/hld-perf/top2-nemochonk`)

Correctness vs spec: PASS. Single stat; restore only for non-HardLink with a comment; sums returns from `file_hardlinks`; removed the unused `inos()`. README documents the attribute policy but — unlike qwen4/qwen3.8/inkling/deepseek — does not document the honest-accounting / dry-run counting change.
Test quality: 4 new tests (16 total). `hardlink_preserves_source_attributes` sets distinct explicit modes (0o644 source vs 0o600 dest) and mtimes (1_600_000_000 vs 1_500_000_000) and asserts the source keeps its own attributes; `dryrun_counts_only_links_that_would_be_performed` uses a pre-linked pair in a group with one candidate; `rerun_reports_no_savings` and `already_linked_files_report_no_savings` cover the remaining spec cases.
Risks: low. README gap (accounting undocumented); commit message ("Fix hardlink accounting and attribute handling") is accurate but minimal.
Verdict: **accept**.

### glimmer — 4506562 (`perf/top2-link-accounting/glimmer`, worktree `/home/john/hld-perf/top2-glimmer`)

Correctness vs spec: PASS. Single stat reused for the classification and, for non-HardLink strategies, the restore; `Ok((metadata.len() * linked, linked))` at the end; sums returns in the caller; removed the unused `inos()`. README documents the attribute policy but does not document the honest-accounting / dry-run counting change — the two README paragraphs added describe only HardLink attributes. Code comment is accurate but placed inside `!dry_run` (fine — it documents the policy where it is applied).
Test quality: 4 new tests (16 total). `hardlink_preserves_source_mtime_and_mode` sets explicit distinct times (1_000_000 vs 2_000_000) and distinct modes (0o640/0o600) and asserts both source and dest end with the source's mode/mtime — the strongest attribute test of the six. `dry_run_reports_would_link_counts` is all-distinct (no pre-linked case, so it does not exercise the zero-count path over a mixed tree); `rerun_reports_zero_saved` and `already_linked_reports_zero_saved` cover the rest.
Risks: low. Tests use `filetime`, which is already a normal dependency, so the added `filetime = "0.2"` in `[dev-dependencies]` is redundant (harmless, but should not ship). README gap: accounting change undocumented.
Verdict: **accept** (with minor cleanups).

## Cross-branch comparison

What the best implementation (qwen3.8-flash-next) does that others miss:
- 5 tests vs the others' 4: adds the explicit **dry-run-over-a-pre-linked-tree** case (`dryrun_skips_already_linked`), which exercises the "skipped candidate counts zero" path in dry-run — the others only do the mixed dry-run case in qwen4 (equivalent, but only one implementation has the dedicated test).
- README documents the accounting change exactly; qwen4 documents it too; inkling documents it in the dry-run section; deepseek documents it in one sentence; nemochonk and glimmer do not document the accounting change at all.
- Accurate inline comment on the attribute skip is present in all six; qwen3.8 additionally notes (correctly) that `set_symlink_file_times` does not follow symlinks, whereas others' notes focus only on `set_permissions`.

Common defects (shared by all six, none blocking):
- No branch exercises a **cross-device** skip on-disk (a synthetic cross-device pair); the zero-count behaviour for that skip is only implicitly covered by the already-linked + dry-run tests. Spec does not require it — noting, not blocking.
- No branch tests the **SymLink / RefLink restore path** after the change; the restore is preserved by construction but untested. Pre-existing tests only cover the symlink strategy's creation, not its post-run attribute restoration.
- None of the attribute-restoration tests cover **atime**; the HardLink tests assert mtime/nsec/mode only. The old code also restored atime; a regression there would slip through.
- Every README describes the policy in prose; none documents the resulting change to `dup[0]` attribute semantics beyond the HardLink bullet (all silent on what happens to `dup[0]`'s ctime/atime). Acceptable for review, worth noting.

Differences among the six (non-blocking): bytes accounting uses the source's `metadata.len()` (qwen4, inkling, deepseek, nemochonk, glimmer) vs the candidate's `link_metadata.len()` (qwen3.8) — equivalent for digest-equal duplicates, but the choice is not called out in any README. Qwen4 and glimmer compute bytes as `len × count` whereas qwen3.8/inkling/deepseek/nemochonk accumulate per-link bytes — same sum, different shape.

## Consensus pick

**qwen3.8-flash-next (45a887c)** — closest to the spec and best to build on:
- One `fs::metadata` per candidate, correctly shared between classification and restore, with a dry-run that stats only what it needs.
- Explicit, code + README-documented HardLink attribute policy (with the symlink-permissions caveat), and honest accounting implemented exactly as specified (returns counted in `hardlink_deduplicate`, not derived from `dup.len()`).
- Most thorough test suite: 5 new tests, all explicit-time-and-mode, distinct mtimes for the attribute case, and a dedicated dry-run-with-pre-linked-pair case.
- Cleanest diff (no Cargo.toml changes; no redundant dev-dependencies; accurate commit message).

Runner-up: **qwen4-35b (24bf414)** — equally spec-compliant with equally robust tests; the only cost is one less test.

Not picked: inkling-2-mini (needs-work on the weak attribute test + commit message); deepseek-1214 (solid; minor wording regression risk); nemochonk-maya-m (solid; README misses the accounting change); glimmer (solid; redundant `filetime` dev-dependency; README misses the accounting change; attribute README text is the only documentation of the policy and omits the dry-run-accounting note).

## Required adjustments (prioritised, concrete)

1. **Inkling (needs-work → accept)** — rewrite `source_attributes_unchanged_after_hardlink_run` to set distinct, explicit mtimes and modes (mirror qwen4/qwen3.8's approach: `filetime::set_file_mtime` + explicit `Permissions::from_mode`), and extend the commit message to mention the HardLink attribute policy. Do not merge as-is.
2. **NemoChonk + Glimmer** — add a README paragraph in the same style as qwen4/qwen3.8 explaining that the final report counts only performed / would-be-performed links (already-linked and cross-device skips count zero). Glimmer additionally: remove the redundant `filetime = "0.2"` from `[dev-dependencies]` (already a normal dependency).
3. **All six** — (optional, not blocking) consider one explicit atime assertion in the HardLink attribute test, and a dedicated cross-device test if the harness ever gains a second-device fixture. Do not expand scope beyond the spec.
4. **Qwen3.8 (pick)** — no changes required; document the source-len vs candidate-len choice of bytes accounting in the README if/when final review is done. (Minor.)

## Verification record

All six branches were built and `cargo test`-run in their worktrees; results:

| branch | tests | new tests | result |
| --- | --- | --- | --- |
| qwen4-35b | 16 | 4 | pass (+ 9 CLI) |
| qwen3.8-flash-next | 17 | 5 | pass (+ 9 CLI) |
| inkling-2-mini | 16 | 4 | pass (+ 9 CLI) |
| deepseek-1214 | 16 | 4 | pass (+ 9 CLI) |
| nemochonk-maya-m | 16 | 4 | pass (+ 9 CLI) |
| glimmer | 16 | 4 | pass (+ 9 CLI) |

No worktree was modified; no branch was pushed; no other files were changed.
