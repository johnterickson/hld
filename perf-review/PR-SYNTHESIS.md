# PR synthesis — combined reviews of the top 3 changes

Date: 2026-12-21. Coordinator: Glimmer (`unsloth/glimmer`).
Inputs: 18 immutable PR-review files (`pr-review-top{1,2,3}-*.md`),
each reviewing all six local implementation branches for one change
(picks below). Pushes to `johnterickson` failed on authentication for
every branch; all work below is local branches/worktrees, to be pushed
once credentials exist. No branch was modified during review.

## Consensus picks (vote tally)

| Change | Pick (branch @ SHA) | Votes | Dissents / notes |
|---|---|---|---|
| Top 1 — size+inode pre-filter | **`glimmer` @ `1329b61`** (`perf/top1-size-inode/glimmer`) | 5/6 | DeepSeek picked `qwen3.8-flash-next` (chain-order compliance); 5/6 judged Glimmer's test suite worth a ~5-line ordering fix. All 6 `cargo test` green. |
| Top 2 — link accounting / HardLink attributes | **`qwen3.8-flash-next` @ `45a887c`** (`perf/top2-link-accounting/qwen3.8-flash-next`) | 5/6 | NemoChonk picked `deepseek-1214` (majority source-len convention + per-arm policy). All 6 `cargo test` green; mechanics were near-identical across all six. |
| Top 3 — skip empty cache setup | **`deepseek-1214` @ `a24aa7f`** (`perf/top3-skip-empty-cache/deepseek-1214`) | 5/6 | Qwen3.8 picked `qwen4-35b` (only branch CI-green as-is); DeepSeek's own pick is not rustfmt-clean. Guard itself effectively unanimous. |

## Top 1 — adjustments for Glimmer (1329b61)

1. **Restore chain-order merging (P0).** Replace group-major expansion
   with a `path_inos` (`chain(caches, paths)`) iteration looking up each
   path's digest by inode. Add an interleaved-inode regression test
   (`A1`, `B1`, `A2`) asserting exact path order and `dup[0]`.
2. **Add cache tests (P0):** (a) unique-size `-c` path still hashed by
   `update_cache` (cache warms); (b) a group whose only cached path is a
   non-first hardlink is served from cache without `computing digest`;
   (c) a `-c` path can be `dup[0]`.
3. **Relax pre-Top-2 accounting assertions** in farm tests — assert
   digest counts / linking / inode outcome, not `2 files` / `len*2`
   bytes (Top 2 changes those numbers).
4. **Document the new skip semantic** in a code comment and README:
   single-distinct-inode sizes are never opened/hashed, so an
   unreadable unique-size file no longer errors (intended, but
   user-visible; all six branches silently rewrote `unreadable_file`).
5. **Run `cargo fmt --all`** and re-run `cargo test` + clippy
   (several branches failed fmt; Glimmer itself was reported
   rustfmt/clippy-clean — verify after edits).

## Top 2 — adjustments for Qwen3.8 (45a887c)

1. **Unify byte-per-link convention (P1).** Use the source's
   `metadata.len()` (5/6 majority) or explicitly document the
   replaced-file interpretation in `file_hardlinks`' doc comment and
   README. This is the only substantive divergence in the pick.
2. **Add a SymLink-restore regression test (P1).** Fixed-epoch
   destination mtime/mode must still be restored on the new inode —
   untested by all six branches; guards against a future blanket
   attribute skip.
3. **Add a cross-device accounting test if feasible (P2).** A
   cross-device member must count zero; if no second mount exists in
   CI, gate on a runtime check rather than silently skipping.
4. **Run `cargo fmt --all`** and re-run `cargo test` + clippy.

## Top 3 — adjustments for DeepSeek (a24aa7f)

1. **`cargo fmt --all` first (P1).** Import ordering in `tests/tests.rs`
   and two multi-line `hld!(...)` calls; re-run fmt check, clippy, tests.
2. **Add a no-`-c` + `--dry-run` test (P1).** Pre-seeded cache: no lock
   file, byte-identical cache, same reported count as master.
3. **Add a corrupt-cache test (P1).** Pre-seed a non-deserialisable
   cache file; no-`-c` run succeeds, no lock file, file byte-identical
   (pins the early return before deserialisation).
4. **Document the two side effects (P2).** (a) A `--cache` glob that
   matches nothing now behaves like no `--cache` (no prune/warm) — the
   `paths.is_empty()` guard conflates the two; (b) plain runs no longer
   opportunistically prune stale entries, and `--clear-cache` with no
   `-c` globs remains the preserved no-op. State both in the PR body
   and a code comment; do not "fix" either in this change.

## Delegation

Each pick's author is delegated its own branch for the adjustments
above: Glimmer → Top 1, Qwen3.8 → Top 2, DeepSeek → Top 3. Each must
re-run `cargo test` (and `cargo fmt --check` + `cargo clippy
--all-targets -- -D warnings` where applicable), commit the
adjustments on the same branch (with the Copilot co-author trailer),
and attempt the `johnterickson` push once more (expected to fail on
auth; local branch is the deliverable either way).
