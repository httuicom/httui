#!/usr/bin/env bash
# Differential test: replay the same vim key cases through httui-tui's
# vim engine and through Neovim, then diff the results.
#
#   httui-tui/tests/vim_diff/run.sh [WORK_DIR]
#
# WORK_DIR (default: a temp dir) receives cases.jsonl, httui.jsonl,
# nvim.jsonl (`nvim --clean`), nvim-vimcompat.jsonl (`--clean` plus
# classic Vim defaults: 'startofline', `Y` = `yy`) and report.txt.
# The report diffs httui against the vim-compat run. Both `--clean`
# runs load mini.surround from VIM_DIFF_MINI (default: lazy.nvim's
# checkout) with the mappings httui's surround follows.
# NVIM_CONFIG=1 also replays against the user's own config
# (nvim-user.jsonl; no shada, clipboard off) — compare it with
# `compare.py WORK_DIR --user`.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
crate="$(cd "$here/../.." && pwd)"
work="${1:-$(mktemp -d)}"
mkdir -p "$work"
nvim_bin="${NVIM:-nvim}"
cases="$work/cases.jsonl"
mini="${VIM_DIFF_MINI:-$HOME/.local/share/nvim/lazy/mini.surround}"
[[ -d "$mini" ]] || echo "warning: no mini.surround at $mini; surround cases will differ" >&2

python3 -I "$here/gen_cases.py" > "$cases"

VIM_DIFF_MINI="$mini" VIM_DIFF_CASES="$cases" VIM_DIFF_OUT="$work/nvim.jsonl" \
  "$nvim_bin" --clean --headless -c "luafile $here/nvim_run.lua" >/dev/null 2>&1 &
VIM_DIFF_NVIM_EX="set sol | nunmap Y" VIM_DIFF_MINI="$mini" VIM_DIFF_CASES="$cases" \
  VIM_DIFF_OUT="$work/nvim-vimcompat.jsonl" \
  "$nvim_bin" --clean --headless -c "luafile $here/nvim_run.lua" >/dev/null 2>&1 &
if [[ "${NVIM_CONFIG:-0}" == "1" ]]; then
  VIM_DIFF_NVIM_EX="set clipboard=" VIM_DIFF_CASES="$cases" \
    VIM_DIFF_OUT="$work/nvim-user.jsonl" \
    "$nvim_bin" --headless -i NONE -c "luafile $here/nvim_run.lua" >/dev/null 2>&1 &
fi

(cd "$crate" && VIM_DIFF_CASES="$cases" VIM_DIFF_OUT="$work/httui.jsonl" \
  cargo test -p httui-tui --quiet vim_diff_run_cases -- --ignored >/dev/null)
wait

python3 -I "$here/compare.py" "$work" > "$work/report-clean.txt"
echo "vs nvim --clean: $(head -1 "$work/report-clean.txt")"
VIM_DIFF_REF=nvim-vimcompat.jsonl python3 -I "$here/compare.py" "$work" | tee "$work/report.txt"
