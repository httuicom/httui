-- Reference runner: replays each case in Neovim and dumps the same
-- JSONL shape as the Rust harness (`vim_diff_tests.rs`).
-- Usage: nvim --clean --headless -c "luafile nvim_run.lua" -- CASES OUT
-- (paths read from $VIM_DIFF_CASES / $VIM_DIFF_OUT).

local cases_path = os.getenv("VIM_DIFF_CASES")
local out_path = os.getenv("VIM_DIFF_OUT")
local out = assert(io.open(out_path, "w"))

local function tc(s)
  return vim.api.nvim_replace_termcodes(s, true, true, true)
end

local esc = tc("<Esc>")

-- Optional extra setup, e.g. VIM_DIFF_NVIM_EX="set sol | nunmap Y" to
-- get classic Vim defaults instead of Neovim's.
local extra = os.getenv("VIM_DIFF_NVIM_EX")
if extra and extra ~= "" then
  vim.cmd(extra)
end

-- VIM_DIFF_MINI = a mini.surround checkout: load it with the mappings
-- httui's surround mirrors.
local mini = os.getenv("VIM_DIFF_MINI")
if mini and mini ~= "" then
  vim.opt.runtimepath:prepend(mini)
  require("mini.surround").setup({
    mappings = {
      add = "ys",
      delete = "ds",
      replace = "cs",
      find = "",
      find_left = "",
      highlight = "",
      update_n_lines = "",
      suffix_last = "",
      suffix_next = "",
    },
    search_method = "cover_or_next",
  })
  pcall(vim.keymap.del, "x", "ys")
  vim.keymap.set("x", "S", [[:<C-u>lua MiniSurround.add('visual')<CR>]], { silent = true })
  vim.keymap.set("n", "yss", "ys_", { remap = true })
end

for raw in io.lines(cases_path) do
  if raw:match("%S") then
    local c = vim.json.decode(raw)
    vim.cmd("silent! enew!")
    vim.bo.swapfile = false
    -- Load the text outside undo history so `u` can't undo the load.
    local ul = vim.bo.undolevels
    vim.bo.undolevels = -1
    vim.api.nvim_buf_set_lines(0, 0, -1, false, c.lines)
    vim.bo.undolevels = ul
    vim.fn.setreg('"', "")
    vim.fn.setreg("/", "")
    vim.fn.setcharsearch({ char = "", forward = 1, ["until"] = 0 })
    vim.fn.setcursorcharpos(c.line, c.col + 1)
    local ok, err = pcall(vim.api.nvim_feedkeys, tc(c.keys), "xt", false)
    local mode = vim.api.nvim_get_mode().mode
    local rec = {
      id = c.id,
      lines = vim.api.nvim_buf_get_lines(0, 0, -1, false),
      line = vim.fn.line("."),
      col = vim.fn.charcol(".") - 1,
      mode = mode,
      reg = vim.fn.getreg('"'),
      regtype = vim.fn.getregtype('"'):sub(1, 1),
    }
    if not ok then
      rec.error = tostring(err)
    end
    out:write(vim.json.encode(rec), "\n")
    if mode ~= "n" then
      pcall(vim.api.nvim_feedkeys, esc .. esc, "xt", false)
    end
  end
end
out:close()
vim.cmd("qa!")
