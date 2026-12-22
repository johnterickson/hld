#!/usr/bin/env bash
# Output is mirrored to $LLAMA_SWAP_LOG (default ~/.local/state/llama-swap/llama-swap.log).
# Set LLAMA_SWAP_LOG_REQUEST_METRICS=0 to omit per-inference summaries.
export LLAMA_SWAP_LOG_REQUEST_METRICS="${LLAMA_SWAP_LOG_REQUEST_METRICS:-1}"
LOG="${LLAMA_SWAP_LOG:-$HOME/.local/state/llama-swap/llama-swap.log}"
mkdir -p "$(dirname "$LOG")"
[ -f "$LOG" ] && [ "$(stat -c %s "$LOG")" -gt 104857600 ] && mv -f "$LOG" "$LOG.1"
exec > >(tee -a "$LOG") 2>&1
exec "$HOME/llama-swap/build/llama-swap-linux-amd64" \
  -config "$HOME/.config/llama-swap/config.yaml" \
  -listen 127.0.0.1:8080 "$@"
