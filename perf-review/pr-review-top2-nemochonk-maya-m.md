# NemoChonk Nano 95B (project-maya/nemochonk-maya-m) — Top 2 link accounting, HardLink attribute policy, and single stat — 2026-12-21

## Per-branch findings

Reviewed each `git diff master...<branch>` for the six local tips. `cargo test --locked --quiet` passed in every worktree (all test targets; no tests skipped). `cargo fmt --check` and `git diff --check` also passed for all six branches.

### perf/top2-link-accounting/qwen4-35b (24bf414)

- **Correctness vs spec:** Compliant. `file_hardlinks` uses one `fs::metadata` per candidate, reuses it for the inode check and non-HardLink attribute restore, removes the old `inos` helper, skips restore for `HardLink`, and returns `(bytes, files)`. The caller sums both values. Bytes use the source's `metadata.len()`, and the README documents both accounting and the attribute policy (`src/hld.rs:182-237`).
- **Test quality:** Four new tests cover already-linked zero accounting, re-run zero accounting, a mixed dry-run with an already-linked member, and source mtime/mode preservation with distinct attributes. The tests are meaningful, although the attribute test uses relative `SystemTime` values rather than fixed epochs.
- **Risks:** No test proves the retained SymLink/RefLink restore behavior or cross-device zero accounting; no direct stat-count assertion. These are common coverage gaps, not observed source defects.
- **Verdict: accept.**

### perf/top2-link-accounting/qwen3.8-flash-next (45a887c)

- **Correctness vs spec:** The single-stat, attribute-policy, and tuple-accounting changes are otherwise compliant. The one inconsistency is `saved_bytes += link_metadata.len()` at `src/hld.rs:215`: this branch charges the replaced file's length, while the other five use the source's `metadata.len()`. For normal digest-equal files the lengths are identical, but the convention is not preserved under stale-cache or post-scan modification scenarios and differs from the existing source-based calculation.
- **Test quality:** Five new tests, including an additional mixed dry-run case and fixed, distinct attribute values, provide good coverage. None distinguishes source-length from destination-length accounting.
- **Risks:** The byte convention should be settled explicitly rather than left as a branch-specific divergence. SymLink/RefLink restoration and cross-device accounting remain untested.
- **Verdict: needs-work** (minor source/accounting cleanup before merge).

### perf/top2-link-accounting/inkling-2-mini (5a5da92)

- **Correctness vs spec:** Compliant. It performs one metadata call per candidate, skips attribute restore only for `HardLink`, retains it for `SymLink`/`RefLink`, uses source `metadata.len()` for savings, and sums the returned tuple in the caller (`src/hld.rs:182-225`). The README documents the policy and accounting.
- **Test quality:** The already-linked, re-run, and mixed dry-run tests are useful. However, `source_attributes_unchanged_after_hardlink_run` (`tests/tests.rs:429`) only snapshots the source's existing attributes; it does not establish distinct fixed mtimes and modes for source and destination. On a coarse-timestamp filesystem or when the modes happen to match, the old restore bug can pass unnoticed.
- **Risks:** The implementation is sound, but the required attribute regression test is not deterministic enough to prove the policy. The common non-HardLink/cross-device coverage gaps also apply.
- **Verdict: needs-work** (test hardening required).

### perf/top2-link-accounting/deepseek-1214 (9d65ff1)

- **Correctness vs spec:** Compliant and the clearest structural expression of the policy. `restore_file_attributes` occurs only in the `SymLink` and `RefLink` match arms, while the `HardLink` arm cannot restore attributes (`src/hld.rs:197-210`). It uses one metadata call per candidate, source-length byte accounting, honest tuple returns, and complete README documentation.
- **Test quality:** Strongest overall. The dry-run test uses two groups—one already-linked pair contributing zero and one linkable pair contributing its own byte count—so it pins both file and byte accounting. The attribute test uses fixed epochs and distinct modes and checks both names after linking.
- **Risks:** The restore call is duplicated across two match arms (minor repetition). Non-HardLink restoration and cross-device accounting still lack direct tests.
- **Verdict: accept.**

### perf/top2-link-accounting/nemochonk-maya-m (264ccf3)

- **Correctness vs spec:** Compliant. The implementation uses one metadata call per candidate, skips restore for `HardLink`, retains it for the other strategies, accumulates source-length bytes and actual/would-be link counts, and sums the tuple in `hardlink_deduplicate` (`src/hld.rs:171-210`). The attribute policy is documented in code and README.
- **Test quality:** Four new tests cover the required real-run, re-run, mixed dry-run, and distinct-attribute cases. The attribute test checks the source and verifies inode equality; it is reasonably discriminating.
- **Risks:** `file_hardlinks` lacks a `(bytes, files)` contract doc comment, and the README documents attributes but not the honest-accounting/dry-run semantics. Non-HardLink restoration and cross-device accounting are untested.
- **Verdict: accept** (documentation tightening recommended).

### perf/top2-link-accounting/glimmer (4506562)

- **Correctness vs spec:** The source change is behaviorally compliant: one metadata call per candidate, HardLink restore skipped, other strategies restored, and `Ok((metadata.len() * linked, linked))` accurately counts performed/would-be links (`src/hld.rs:171-223`).
- **Test quality:** `hardlink_preserves_source_mtime_and_mode` is strong and checks both paths. However, `dry_run_reports_would_link_counts` (`tests/tests.rs:395`) uses three entirely unlinked files. Master would also report two files and `2 × len` bytes, so this test does not prove the new dry-run skip/accounting rule. The real-run already-linked and re-run tests do not catch a dry-run-only regression.
- **Risks:** The README omits the accounting semantics. `Cargo.toml` also adds a redundant `filetime = "0.2"` dev-dependency even though `filetime` is already a regular dependency; this is harmless but unnecessary scope creep.
- **Verdict: needs-work** (replace/strengthen the dry-run test and clean up the manifest/docs).

## Cross-branch comparison

DeepSeek does the best job of making the attribute policy structurally unavoidable: only SymLink and RefLink can call `restore_file_attributes`, while HardLink has no restore path. It also has the most discriminating dry-run test and the strongest fixed-attribute assertions. Qwen4 and NemoChonk are solid simpler alternatives; Qwen3.8 has broader tests but the lone destination-length accounting divergence.

Common defects/gaps across all six:

- No branch adds a regression test proving that SymLink/RefLink attribute restoration is still performed after the HardLink exception.
- No branch tests cross-device skips contributing zero bytes/files; all fixtures are single-device.
- No branch directly verifies the “one metadata call per hardlink” requirement or the absence of an additional dry-run attribute-restore stat. The source does perform one stat for inode classification, so this is a coverage gap rather than a demonstrated violation.
- Test quality varies materially: Glimmer's dry-run test is non-discriminating, Inkling's attribute test relies on incidental attributes, and Qwen4 uses less deterministic relative timestamps.
- NemoChonk and Glimmer omit accounting from the README; Glimmer additionally has a redundant dev-dependency. Qwen3.8 alone uses destination length for bytes saved.

## Consensus pick

**`perf/top2-link-accounting/deepseek-1214` (`9d65ff1`) is the best base.** Its implementation matches the spec, makes the HardLink/SymLink/RefLink policy explicit in the match arms, uses the majority source-length accounting convention, has complete documentation, and has the strongest tests that distinguish the new behavior from master. Build on this branch and add the common missing regression tests rather than merging Glimmer, Inkling, or Qwen3.8 as-is.

## Required adjustments

1. **Glimmer, before considering that branch:** rewrite `dry_run_reports_would_link_counts` with a group containing both an already-linked member and a linkable member, and assert the resulting file count and bytes. Remove the redundant `[dev-dependencies] filetime` entry and add the honest-accounting paragraph to the README.
2. **Qwen3.8, before considering that branch:** change `src/hld.rs:215` to use the source `metadata.len()` (or explicitly specify and test a different accounting contract). Aligning with the other five branches and the selected DeepSeek base is preferable.
3. **Inkling, before considering that branch:** set fixed, distinct source/destination mtimes and modes in `source_attributes_unchanged_after_hardlink_run`, then assert the source attributes and the shared inode after the real run.
4. **On the selected DeepSeek base (and ideally all branches):** add a SymLink attribute-restoration regression test, a RefLink test where the filesystem supports it, and a cross-device test if a second-device fixture is available. These cover the retained half of the attribute policy and the zero-accounting skip rule.
5. **NemoChonk documentation cleanup:** add the `(bytes, files)` contract comment to `file_hardlinks` and document performed/would-be link accounting in the README.
6. **Qwen4 minor hardening:** replace relative `SystemTime` values in the attribute test with fixed epochs for portability across filesystems.
