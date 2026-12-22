Experiment: a multi-model "council"
=====================================

This fork is an experiment in using several different local models as a
"council" in a single Copilot CLI session, rather than one model doing
everything. Six models from six different families — Qwen4, Qwen3.8
Flash, Inkling, DeepSeek, NemoChonk, and Glimmer (the coordinator,
also a council member) — reviewed this small Rust repo for speed
improvements, critiqued each other's synthesis, and independently
implemented the resulting top-3 changes. Every artifact is preserved
verbatim and read-only under [`perf-review/`](perf-review/).

The process ran in phases: six independent initial reviews →
coordinator synthesis → six critiques of the synthesis → a final
plan with pros/cons and a top 3 → six independent implementations
of each top-3 change (18 branches) → six combined PR reviews per
change → adjustments delegated to the consensus pick's author. The
top 3 merged are: hash only size-colliding, distinct-inode
candidates; honest link accounting with a HardLink attribute policy;
and skipping cache setup when no cache globs are given. The
conclusion, in short: helpful for design decisions and
error-catching, wasteful as a default workflow — see
[`perf-review/reflections.md`](perf-review/reflections.md).

The local model serving configuration used for the experiment is
snapshotted under [`setup/`](setup/), and reusable role definitions
for a council process are in [`.github/agents/`](.github/agents/).

### Council process artifacts (`perf-review/`)

| Stage | Document |
| --- | --- |
| Initial reviews | [`01-qwen4-35b`](perf-review/01-qwen4-35b-initial.md) · [`02-qwen3.8-flash-next`](perf-review/02-qwen3.8-flash-next-initial.md) · [`03-inkling-2-mini`](perf-review/03-inkling-2-mini-initial.md) · [`04-deepseek-1214`](perf-review/04-deepseek-1214-initial.md) · [`05-nemochonk-maya-m`](perf-review/05-nemochonk-maya-m-initial.md) · [`06-glimmer`](perf-review/06-glimmer-initial.md) |
| Synthesis | [`00-combined-summary.md`](perf-review/00-combined-summary.md) |
| Critiques | [`01-qwen4-35b`](perf-review/critique-01-qwen4-35b.md) · [`02-qwen3.8-flash-next`](perf-review/critique-02-qwen3.8-flash-next.md) · [`03-inkling-2-mini`](perf-review/critique-03-inkling-2-mini.md) · [`04-deepseek-1214`](perf-review/critique-04-deepseek-1214.md) · [`05-nemochonk-maya-m`](perf-review/critique-05-nemochonk-maya-m.md) · [`06-glimmer`](perf-review/critique-06-glimmer.md) |
| Final plan | [`FINAL-PLAN.md`](perf-review/FINAL-PLAN.md) |
| PR reviews (Top 1: size+inode pre-filter) | [`qwen4-35b`](perf-review/pr-review-top1-qwen4-35b.md) · [`qwen3.8-flash-next`](perf-review/pr-review-top1-qwen3.8-flash-next.md) · [`inkling-2-mini`](perf-review/pr-review-top1-inkling-2-mini.md) · [`deepseek-1214`](perf-review/pr-review-top1-deepseek-1214.md) · [`nemochonk-maya-m`](perf-review/pr-review-top1-nemochonk-maya-m.md) · [`glimmer`](perf-review/pr-review-top1-glimmer.md) |
| PR reviews (Top 2: link accounting) | [`qwen4-35b`](perf-review/pr-review-top2-qwen4-35b.md) · [`qwen3.8-flash-next`](perf-review/pr-review-top2-qwen3.8-flash-next.md) · [`inkling-2-mini`](perf-review/pr-review-top2-inkling-2-mini.md) · [`deepseek-1214`](perf-review/pr-review-top2-deepseek-1214.md) · [`nemochonk-maya-m`](perf-review/pr-review-top2-nemochonk-maya-m.md) · [`glimmer`](perf-review/pr-review-top2-glimmer.md) |
| PR reviews (Top 3: skip empty cache) | [`qwen4-35b`](perf-review/pr-review-top3-qwen4-35b.md) · [`qwen3.8-flash-next`](perf-review/pr-review-top3-qwen3.8-flash-next.md) · [`inkling-2-mini`](perf-review/pr-review-top3-inkling-2-mini.md) · [`deepseek-1214`](perf-review/pr-review-top3-deepseek-1214.md) · [`nemochonk-maya-m`](perf-review/pr-review-top3-nemochonk-maya-m.md) · [`glimmer`](perf-review/pr-review-top3-glimmer.md) |
| PR synthesis | [`PR-SYNTHESIS.md`](perf-review/PR-SYNTHESIS.md) |
| Reflections | [`reflections.md`](perf-review/reflections.md) |

### Reusable council agents (`.github/agents/`)

| Agent | Role |
| --- | --- |
| [`council-orchestrator`](.github/agents/council-orchestrator.agent.md) | Runs phases, freezes artifacts, delegates |
| [`council-reviewer`](.github/agents/council-reviewer.agent.md) | Independent initial review |
| [`council-synthesizer`](.github/agents/council-synthesizer.agent.md) | Combines reviews with per-item provenance |
| [`council-critic`](.github/agents/council-critic.agent.md) | Adversarial critique of a synthesis |
| [`council-implementer`](.github/agents/council-implementer.agent.md) | Implements one spec in its own worktree |
| [`council-pr-reviewer`](.github/agents/council-pr-reviewer.agent.md) | Reviews all branches for one change |
| [`council-adjuster`](.github/agents/council-adjuster.agent.md) | Applies synthesised adjustments to the consensus pick |

### Local model setup (`setup/`)

Snapshots of the machine configuration used for the experiment:
[`llama-swap.sh`](setup/llama-swap.sh) (launcher),
[`config.yaml`](setup/config.yaml) (llama-swap model config),
[`providers.json`](setup/providers.json) (Copilot local providers),
and [`copilot-instructions.md`](setup/copilot-instructions.md)
(model-selection guidance).

---

Hard Link Deduplicator
======================

`hld` finds the duplicated files and hardlinks them together in order to save
some disk space. And it's made to be fast!

Here is an example session on a modern (2017) laptop:

```fish
$ du -sh myproject ~/.m2
896M    myproject
912M    .m2
$ time hld -r -c ~/.m2 myproject
420.23 MB saved in the deduplication of 675 files
real 0.47
user 1.17
sys 0.22
```

420MB — 46% of the build directory size — saved in just 0.5 seconds :-)

[![CI Status](https://github.com/glehmann/hld/actions/workflows/ci.yml/badge.svg)]([text](https://github.com/glehmann/hld/actions))

Features
--------

It works with all the available core by default and uses the [BLAKE3](https://blake3.io/)
hashing function in order to be both very fast and with an extremely low
chance of collision.

Because of its caching feature, it is an efficient way to deduplicate files
that might have been copied by some automated process — for example a maven
build.

Only files whose size is shared by at least one other distinct inode are
opened and hashed. A size belonging to a single distinct inode is never
opened or hashed, so an unreadable file with a unique size no longer
produces an error — it simply cannot be a duplicate.

Usage
-----

#### globs

`hld` takes a set of globs as argument. The globs are used to find the
candidate files for deduplication. They support the `**` notation to traverse
any number of directories. For example:

* `hld "target/*.jar"` deduplicates all the `jar` files directly in the `target`
  directory;
* `hld "target/**/*.jar"` deduplicates all the `jar` files in the `target`
  directory and its subdirectories.

Several globs may be passed on the command line in order to work with
several directories and/or several file name patterns. For example:
`hld "target/*.jar" "images/**/*.png"`.

Note: the quotes are important to avoid the glob expansion by the shell.
In case of large directories, the shell may not be able to pass all the
files contained there.

#### caching

In addition to the raw globs of the previous chapter, some cached globs may
be used. They act all the same than the raw globs, but their BLAKE3 digest
value is saved for a latter reuse. They must be used on files that are
guarenteed to *not* change. Cached globs are passed with a `--cache`,
or `-c` option.

For example: `hld "target/*" --cache "stable/*"` will deduplicate
all the files in both `target` and `stable`, and will also cache the
digests of the files in `stable`. The cached digests of `stable` will
then be reused at a latter `hld` call, in order to speed up the execution.

The quotes are very important in this case: without them, the globs would
be expanded by the shell, and only the first file of the set would be
cached.

The cache path may be specified with the `--cache-path` option or `-C`,
in order to deal with several sets of caches, depending on the execution
context.

The cache may be cleared with the option `--clear-cache`.

#### recursive

The `--recursive` or `-r` option simplify the command line usage when working
with all the files in some directories. For example, the two following
commands are strictly equivalents:

```fish
hld -r -c ~/.m2 myproject
```

```fish
hld -c "$HOME/.m2/**/*" "myproject/**/*"
```

#### dry run

Using the option `--dry-run` or `-n` prevents `hld` to modify anytring on
the disk, cache included.

For example: `hld "target/*" --cache "stable/*" --dry-run` only show how many
files would be deduplicated and how much space would be saved, but actually
does nothing.

#### linking strategy and file attributes

The `--strategy` or `-s` option selects how duplicates are linked:
`hardlink` (the default), `symlink` or `reflink`.

When a set of duplicates is linked, the first file found is the
*authoritative* one: it becomes the target of all the other links. With
`hardlink`, all the links share that file's inode, so `hld` does *not*
restore the attributes (timestamps and permissions) of the files it
replaced — the authoritative file's attributes are kept for the whole
group. With `symlink` and `reflink`, a new inode is created for each link,
so `hld` restores the timestamps and permissions of the replaced file on
the new link (note that setting permissions on a symlink follows it to its
target).

The summary displayed at the end of a run counts only the links that were
actually created — or that would be created with `--dry-run`. Files already
linked to the same inode, or residing on another device, are skipped and
count for nothing. Each counted link accounts the size of the file it points
to — the authoritative first duplicate of the group — not the size of the
file that was replaced.

#### log level

The amount of output displayed by `hld` can be controlled by the `--log-level`
or `-l` option. It accepts the following values, from the most verbose to
the most quiet: `trace`, `debug`, `info` (the default level), `warn`, `error`.

#### parallelism

By default `hld` maximize the number of cores it is working on, in order to
complete its task as fast of possible. The `--parallel` or `-j` options let
you change the number of threads to run in parallel.

For example, `hld -j1 "myproject/*"` forces `hld` to run single threaded.

#### shell completion

`hld` can generate the completion code for several shells (fish, zsh, bash, …).
Just run it with the `--completion` option followed by the shell type, and save
the produce code in the appropriate location. For example, for fish:

```fish
hld --completion fish > ~/.config/fish/completions/hld.fish
```

The completion is usually activated in the new shell instances, but may be
activated by sourcing the file. Again for fish:

```fish
source ~/.config/fish/completions/hld.fish
```

Install
-------

`hld` is currently only available from sources. To install it, you need
a [Rust installation](https://www.rust-lang.org/). `hld` compiles with rust
stable or newer. In general, `hld` tracks the latest stable release of the
Rust compiler.

```
$ git clone https://github.com/glehmann/hld
...
$ cd hld
$ cargo install
...
$ $HOME/.cargo/bin/hld --version
hld 0.1.0
```

Building
--------

You need a [Rust installation](https://www.rust-lang.org/). `hld` compiles
with rust stable or newer. In general, `hld` tracks the latest stable release
of the Rust compiler.

To build `hld`:

```
$ git clone https://github.com/glehmann/hld
...
$ cd hld
$ cargo build --release
...
$ ./target/release/hld --version
hld 0.1.0
```

Testing
-------

To run the full test suite, use:

```
$ cargo test
...
test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out

```

from the repository root.

Releasing
---------

In order to produce a small easy to download executable, just do a release
build followed by:

```
$ strip target/release/hld
$ upx --ultra-brute target/release/hld
```

Code coverage
-------------

The code coverage may be computed with [kcov](https://simonkagstrom.github.io/kcov/).
Make sure the `kcov` executable is in the `PATH` then run:

```fish
$ cargo test --features kcov -- --test-threads 1
```

The report is available in `target/x86_64-unknown-linux-gnu/debug/coverage/index.html`.

TODO
----

* factorize the computation of the digest in the cached and non cached files
* which duplicate do we keep when symlinking? The first one? From the caches if possible?
