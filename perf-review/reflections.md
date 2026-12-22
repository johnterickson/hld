# Reflections — the multi-model "council" experiment

Date: 2026-12-21. Coordinator: Glimmer (`unsloth/glimmer`).
Subject repo: `hld`, a ~500-line Rust deduplicator. This document
assesses the process, not the code: what the council approach bought,
what it wasted, and what to do differently next time.

## What was attempted

Six models from six different families (Qwen4, Qwen3.8 Flash,
Inkling, DeepSeek, NemoChonk, Glimmer) acted as a council, in phases:

1. **Independent initial reviews** (6 files, ~1,800 lines): speed
   focus, `file:line` citations, measured-vs-guessed labelling.
2. **Synthesis** by the coordinator (Glimmer, who was also a council
   member) into one combined summary.
3. **Critiques** of that summary by all six (all voted "accept with
   changes").
4. **Final plan** with pros/cons of three options and a top 3.
5. **Six independent implementations of each top-3 change** (18
   branches, one per member per change).
6. **Six combined PR reviews per change** (18 reviews), a synthesis,
   and adjustments delegated to the consensus pick's author.

Outcomes: PRs #1 (size+inode pre-filter) and #3 (skip empty cache
setup) merged; PR #2 (honest link accounting) had a test conflict
after #1+#3 merged, was rebased, and is `MERGEABLE`. Every
implementation passed its own test suite on first submission. All
33 process artifacts are preserved read-only in this directory.

## What worked

- **Independence prevented anchoring.** The initial reviews
  converged on the same real hotspots (size filter, inode race,
  redundant `statx`, unconditional cache setup) without seeing each
  other, which is stronger evidence than one model repeating itself.
  One reviewer (Qwen3.8 Flash) did actual cold-cache and `strace`
  measurement and produced an exact syscall model of the code; the
  others mostly code-traced. Having *one* measurement-driven member
  was the single most valuable property of the set.
- **Critiquing the synthesis was the highest-value phase.** All six
  critiques caught real errors the coordinator had introduced:
  overstated "consensus"/"unanimous" labels, conflated benchmark
  numbers (a 23,513-`statx` run merged with a separate +140%
  wall-time run), a wrong justification for skipping attribute
  restoration, and current-vs-future cache-trust confusion. The
  final plan is materially better than the first synthesis.
- **Parallel implementations exposed real defects.** Combined
  reviews caught a cache-before-size ordering that could link
  files of differing sizes from a stale cached digest, group-major
  reordering breaking `dup[0]` order, non-discriminating tests,
  `fmt` failures, and a byte-per-link convention divergence. None
  of the six authors saw their own defect; cross-review did.
- **Immutable artifacts + worktrees made it auditable.** Freezing
  every review read-only and implementing in separate worktrees
  meant critiques and PR reviews always reviewed the same thing,
  and no member could silently rewrite another's work.
- **"Give up allowed" was safe.** No member needed it, but stating
  it up front removed pressure to ship a bad implementation.
- **Consensus picks were decisive.** 5/6 votes for each change
  (Top 1: Glimmer; Top 2: Qwen3.8; Top 3: DeepSeek) gave the
  adjustment step an unambiguous owner.

## What was wasteful or weak

- **Six initial reviews was over-provisioned for a 500-line repo.**
  After three or four, new suggestions were mostly restatements.
  Most reviews guessed at impact; only one measured. The ~7,400
  lines of process artifacts cost far more attention than the
  changes they justified.
- **Six implementations of a trivial change was pure duplication.**
  For Top 3 the guard was effectively identical in all six
  branches; the combined reviews were largely confirmatory. The
  value of N implementations is proportional to how contested or
  subtle the change is — Top 1 (ordering/cache semantics) earned
  it, Top 3 did not.
- **Single-model serving made every handoff expensive.** The local
  server loads one model at a time, so each subagent switch cost
  minutes; one critique died on a server restart and had to be
  retried, another review was interrupted mid-run. Parallelism
  across models was mostly sequential in practice.
- **Environment checks came too late.** All 18 initial pushes
  failed on authentication; only after the user logged in with
  `gh` did pushes work. Checking `gh auth status` before the
  implementation phase would have saved a round of retries and
  confusion.
- **Merge order created a latent breakage.** PR #3's tests were
  written before PR #1's size filter existed and asserted a digest
  computation for a lone unique-size file; they failed on merged
  `master` itself. This was only caught when PR #2 was rebased.
  There was no CI-green check on `master` after each merge, and no
  combined integration test of the top 3 together.
- **The coordinator's synthesis was the weakest link.** It
  overclaimed provenance ("consensus", "unanimous", "only X
  flagged") and conflated measurements — exactly the errors the
  critique phase then had to spend effort undoing. A synthesis
  template that forces per-item counts (`n/6`, measured/inferred)
  would have prevented most of it.
- **Dual role is risky.** Glimmer both authored a review and
  synthesised all six; it under-credited its own review in the
  synthesis (and still caught that in its own critique). The
  separation only worked because the critique phase was mandatory
  and explicit.
- **All critiques said "accept with changes".** The verdict scale
  never produced a rejection, so it is unclear whether the process
  can actually kill a bad synthesis — it can only patch it.

## Verdict

Helpful for *design decisions and error-catching*, wasteful as a
default workflow. For a 500-line repo the council cost roughly an
order of magnitude more effort than the changes warranted; for a
risky, contested, or high-stakes change the same machinery caught
genuine data-loss and accounting defects that a single pass would
likely have missed. Use it selectively, at smaller scale.

## What to do differently next project

1. **Scale the council to the stakes.** Default: 3 members from
   different families — one measurement-focused (must run the
   binary, `strace`, cold fixtures), two code-tracing. Five or six
   only for architectural or safety-critical decisions.
2. **Require measurement from at least one member; label everything
   else inferred.** Impact claims without a run should be marked
   "unmeasured" in the synthesis template, not averaged in.
3. **Implementations: 1–3, not 6.** One implementer for mechanical
   guards, two or three (different families) for subtle changes.
   Combined review by 2–3 members, not all of them. Keep the
   consensus-pick → adjustment delegation; it worked well.
4. **Synthesis template with provenance.** Every item: `n/N`
   support, measured/inferred tag, file:line evidence, and a
   "dissent" field. No "consensus"/"unanimous" without a count.
5. **Preflight the environment before implementation:** `gh auth
   status`, remotes, credential helper, CI command, baseline
   `cargo test`. Decide local-only vs push up front.
6. **Gate merges on CI and test combinations.** Run the full suite
   on `master` after each merge, and integration-test the top-N
   together before the last PR's rebase. Put new tests in a
   separate module or at a unique anchor to avoid EOF-append
   conflicts on rebase.
7. **Keep the good machinery:** immutable read-only artifacts,
   separate worktrees, independence rules (no reading peers'
   files), "give up allowed", explicit coordinator/member
   separation in the critique phase, timeboxed phases with a
   pre-agreed stop condition (two critique rounds maximum).
8. **Write the PR description from the reviews, not from memory** —
   it forces the deliberations/tradeoffs to be recorded while the
   evidence is fresh.

## Reusable role definitions

The roles used here are written as Copilot CLI custom agents in
`.github/agents/` (discovered as `<name>.agent.md` from the repo
root), each encoding the guardrails above:

| File | Role |
|---|---|
| `.github/agents/council-orchestrator.agent.md` | Runs phases, freezes artifacts, delegates; never reviews its own synthesis alone |
| `.github/agents/council-reviewer.agent.md` | Independent initial review; measures where it can |
| `.github/agents/council-synthesizer.agent.md` | Combines reviews into one summary with per-item provenance |
| `.github/agents/council-critic.agent.md` | Adversarial critique of a synthesis; verdict with reasons |
| `.github/agents/council-implementer.agent.md` | Implements one spec in its own worktree/branch; tests; may give up |
| `.github/agents/council-pr-reviewer.agent.md` | Reviews all branches for one change; names a consensus pick |
| `.github/agents/council-adjuster.agent.md` | Consensus-pick author; applies the synthesised adjustments |
