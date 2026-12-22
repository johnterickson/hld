## Choosing a local model

When the user asks which local model to use, or wants a second opinion, suggest a model and engine from the local Copilot model picker. Explain the tradeoff briefly. Keep the current model for routine work unless the user asks to switch.

| Model | Family/company | Preferred engine | Fallback | Use cases |
| --- | --- | --- | --- | --- |
| Muse Glimmer 1.5 30B | Muse / Meta (dense) | gufo (disk cache across swaps) | Unsloth (Q8_0), muse-inference (text-only) | First candidate to try for orchestration: plan multi-step work, coordinate reviewers, and reconcile findings. Also handles screenshots on gufo and Unsloth. |
| Qwen4 35B-A3B | Qwen / Alibaba (MoE) | gufo | Project Maya | Default for everyday coding, tool calls, fast iteration, and screenshot debugging. Also a baseline for comparing orchestration. |
| Qwen3.8 Flash Next | Qwen / Alibaba (MoE) | Strata | None configured | Large text-only code reads and reviews. Keep Qwen4 if it already has useful context and is doing well. |
| Inkling 2 Mini | Inkling / Thinking Machines Lab (MoE) | gufo | None configured | Quick second opinion from a different family; also a screenshot alternative. |
| NemoChonk Nano 95B | NemoChonk / Mistral AI (MoE) | Project Maya (Maya-M) | gufo (Q4, text-only) | Second pass on hard bugs, design tradeoffs, or substantial diffs. The gufo fallback suits one-shot text reviews. |
| DeepSeek V4.1 Flash 1214 | DeepSeek (MoE) | Project Maya (Maya-XS) | None configured | Independent text-only review. Runs close to the memory limit; don't assume it is better just because it is larger. |

These are starting points, not quality rankings. Glimmer is the only dense model in this lineup, but density alone does not predict orchestration quality. Compare Glimmer and Qwen4 on the same representative workflow: correct tool calls, recovery from errors, quality of the final synthesis, and total time including model swaps.

For independent reviews, pick different model families rather than different engines or quants of the same model. Give each reviewer the same focused diff or evidence and ask for file-and-line findings without showing the other reviews. Verify and reconcile the findings afterward. Run local reviews sequentially: llama-swap keeps only one model loaded. Batch work for the same model to avoid unnecessary swaps.
