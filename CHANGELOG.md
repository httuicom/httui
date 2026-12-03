# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog 1.1](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

Post-0.4.19 work lands here.

## [0.4.19] - 2026-12-02

### Changed

- **TUI**: one tab bar for notes and blocks. A block opened in a new tab — sidebar `Enter` while the pane already shows a block, `Ctrl-Enter`, or `Ctrl-T` for an empty one — is now a tab of the app's tab bar next to the notes, named after the block (`1 asdf.md │ 2 SQL db1 │ 3 POST req2 • │ 4 tono.md`, with ` •` while its draft is unsaved), instead of a second strip of tabs inside the BLOCKS pane. A BLOCKS pane shows one block: choosing a pane for a block while splits are open shows it there, in place of the pane's own. The same keys move over notes and blocks — `gt` / `gT`, `Ctrl-PgDn` / `Ctrl-PgUp`, a count before `gt`, and the tab picker (`gb` / `Alt-T`), which names block tabs too. `Ctrl-Q` is now **Close tab** (`tab_close`, under Panes & tabs): it closes the active tab, note or block, with every pane in it, from either view; a `blocks_tab_close` key in config.toml moves over to it. `Ctrl-T` (**New block tab**) works from DOC view too. Closing a pane or a tab (`Ctrl-Q`, `:q`, `:wq`, `Ctrl-W q`) or quitting (`Ctrl-C` in vim normal mode) while a block draft is unsaved asks to save or discard it first, like leaving BLOCKS view does; `:q!` still drops it. A session saved with several block tabs in a pane reopens each of them as a tab of its own, right after the tab it was in. Opening a note no longer jumps to a block tab holding it.
- **TUI**: a split between BLOCKS view panes no longer draws a divider line: the cards' own borders already separate them, and the gap stays blank. A split with a DOC pane keeps its divider.

## [0.4.18] - 2026-12-02

### Added

- **TUI**: vim surround, behaving like mini.surround mapped to `ys` / `ds` / `cs`. `ys{motion}{char}` adds a surrounding around a motion or text object, `yss{char}` around the line (past its indent and trailing blanks), `ds{char}` deletes one, `cs{old}{new}` replaces it, and visual `S{char}` adds one around the selection, charwise or linewise. `(` `[` `{` `<` add their brackets with an inner space and, when deleting or replacing, take the whitespace inside along; `)` `]` `}` `>` don't. `b` is any bracket pair, `q` any quote, `t` a tag and `f` a function call (both ask for the name at a prompt when added), `?` asks for both parts, and any other char surrounds as itself. `ds` / `cs` act on the narrowest surrounding around the cursor, else the next one, looking at the line first and then 20 lines around it; a count picks the n-th one outwards, and a count before `ys` / `S` repeats the added parts. Each is one undo step and `.` repeats an add, delete or replace like neovim does. Works in notes, block bodies and BLOCKS fields.

### Changed

- **TUI**: BLOCKS view draws each block in the same rounded card as DOC view: the DOC header (state dot, kind, alias, method and host or connection or cwd, and your run / history / export / settings keys, BLOCKS' `r` included), the DOC status footer (connection, path, last run's summary), and each region as a tab row over a `───` rule — the HTTP request line (`GET https://…`) under the header, then `Params · Headers · Body` and `Body · Headers · Cookies · Timing · Raw`; `Query` and `Result · Messages · Plan · Stats` for DB; `Command` and `Output · Stderr · Raw` for shell. The focused region no longer sits on a lifted panel with an accent rail: only its active tab is underlined in the accent color (the request line's URL, or the header's connection / cwd, for the first region), and the focused field inside it is underlined the same way, with no background. The last run's summary moved from the response tab row to the footer; a run in progress is named at the end of the output tab row. In short panes the request and response share the height so both tab rows stay visible, and in narrow panes (DOC cards too) the tabs close up their gaps before one is cut and the footer drops its `connected` label before shortening the path. The block tab strip above the card drops its backgrounds, and the header never glues its key hint to the host. The `region_focus_bg` palette slot is gone; a `[palette]` override of it is ignored.

### Fixed

- **TUI**: exporting a DB result (CSV, JSON, Markdown, INSERT) includes every row, not only the pages scrolled into view: the rest is fetched first, in large pages, and the status shows the progress; Esc or Ctrl-C stops it.
- **TUI**: in BLOCKS view a DB result loads its next page as the cursor nears the last loaded row, like the editor does; on that last row the cursor waits for the page instead of leaving the result.

## [0.4.17] - 2026-12-01

### Added

- **TUI**: a ref can read a block of another note of the vault: the note's vault-relative path, then the alias, then the usual path — `{{notes/api/auth.md/login.response.body.token}}`, `{{auth.md/login.response.status}}` for a note at the root, `{{notes/ops/deploy.md/build.stdout}}` for a shell block. Any aliased block of that note can be named (not only the ones above), HTTP and DB results go through `response` as in local refs, and the value is the block's latest saved result, read from its open buffer when the note is open and from disk otherwise. When a run (DOC or BLOCKS, any block type) needs such a block and it has no saved result yet, that block runs first — with its own dependencies, in its note and in further notes — its result is saved under its note and shown in every open copy of it, and the run goes on; the status bar says what is running (`running login in notes/api/auth.md…`) and cancel stops the whole chain. Shell blocks and DB writes are never run for you (`run build in notes/ops/deploy.md first: shell blocks never run on their own`), a loop across notes is refused with its hops (`a.md/x → b.md/y → a.md/x`), and a missing note or alias, or a path to the note the ref is in, says so. With httui-lsp's cross-note support, ref completion walks a note path in both input profiles — `/` offers the folder's subfolders and notes, accepting one goes on to the next level or the note's aliases — and the note path is drawn as a path (the new `httui.note` token).

### Fixed

- **TUI**: on the very first run, after picking a vault, `Cmd` and `Ctrl-Shift` keys work and hints show `Cmd-Enter` — the picker's leftover key reader used to make the editor think the terminal couldn't report them.

## [0.4.16] - 2026-12-01

### Added

- **TUI**: every command is listed and remappable from one table. Settings › Keymaps shows each action by name, grouped by category, with its Standard and Vim keys side by side, a `/` search, and a detail line with the description, the exact config line, the default and any conflict; Enter records a new key (a sequence such as `g s` for Vim), `a` adds an alternate, `d` removes, `r` resets, and conflicting keys are refused. Vim's app commands (`g s`, `g h`, `g x`, `K`, BLOCKS keys, tabs and panes…) are now remappable through a new `[keymap.vim]` table in config.toml (a string or a list of alternates, keys separated by spaces); `[keymap]` keeps the Standard keys as before. The vim grammar (motions, operators, text objects) and dialog keys stay built in but are listed. The help (`g?`) and on-screen hints show your keys. Settings writes config.toml in place, keeping your comments and order.
- **TUI**: bindings can use the Command key (`cmd+`, also `super+`) in terminals that report it through the kitty keyboard protocol, such as Rex or kitty. Run block is `Cmd-Enter` by default, both from the editor and while a BLOCKS field is open, with `Alt-R` kept as an alternate. Help and hints only show Cmd keys when the terminal can deliver them.
- **TUI**: vim registers, marks and macros. Registers `"a`–`"z` (`"A`–`"Z` append), `"0` (last yank), `"1`–`"9` (delete history), `"-` (small delete), `"_` (black hole) and `"+` / `"*` (system clipboard), plus `Ctrl-R {reg}` in insert mode. Marks `m{a-z}` with `'` / `` ` `` and `''`, which follow their line when lines are added or removed above them. Macros `q{reg}` … `q`, `[count]@{reg}`, `@@` and `@:`; a failing command stops the macro. Counted inserts (`3iZ<Esc>`, `3oZ<Esc>`) and autoindent on `o` / `O`.
- **TUI**: vim motions, search and edits closer to neovim. New motions `W` `B` `E` `ge` `gE`, `{` `}`, `(` `)`, `%` (and `{N}%`), `H` `M` `L`, `_` `+` `-` `g_` `|`, `<BS>` / `<Space>`, all taking counts; text objects `iW` `aW` `is` `as` `ip` `ap` `it` `at` (and counts); `J` / `gJ`, `r{char}` (`r<CR>` splits), replace mode `R`, `~` / `g~` / `gu` / `gU`, `>` / `<` (by the indent unit, in spaces), `Ctrl-A` / `Ctrl-X` (decimal and hex), all undoable and repeatable with `.`. Search takes vim regex (`\<word\>`, `\(a\|b\)`, `\+`, `\{n,m}`, classes, `\c`) and offsets (`/pat/e`, `/pat/+1`), `*` / `#` / `g*` / `g#` search the word under the cursor, `gn` / `gN` select the next match, and a search works as an operator motion (`d/pat<CR>`, `c?pat<CR>`, `dn`). Visual mode gains `f` `t` `%` `}` and the new objects, `v` ↔ `V` switching, `~` `u` `U` `>` `<` `J` `r` `D` `Y` `C`, and `.` repeats visual changes.

### Changed

- **TUI**: vim operators behave like neovim:
  - `p` after a delete pastes what was deleted. Yanks still also reach the system clipboard; deletes don't.
  - A motion that fails (`df` with no match, `dj` on the last line) no longer runs its operator.
  - `dw` / `cw` at the end of a line no longer join lines, and `cw` acts like `ce`.
  - `dd` on the last line leaves no blank line.
  - `dF` / `dT` are exclusive.
  - `c` over an empty range still enters Insert.
  - `:%s` is one undo step.
  - The cursor never rests past the last character, and undo puts it where the change started.
- **TUI**: vim `r` is replace, so running the block under the cursor is `Cmd-Enter` or `Alt-R` in the editor and in an open BLOCKS field (`r` still runs from BLOCKS navigation); `Ctrl-X` decrements (Explain query is `Alt-X`); `gE` and `gN` are motions (environment picker `Alt-E`, new block `Alt-N`). Old bindings can be restored under `[keymap.vim]`.
- **TUI**: vim `{N}G` / `:N` go to source line N even below a block; `w` / `b` stop on empty lines and cross into blocks; `j` / `k` stop on a shorter line's last char, keep to line ends after `$`, and count tabs to the next tabstop; search runs through every block, including the rest of the one the cursor is in; `gv` restores both ends of the selection; `viw`, `vi"` work inside blocks.
- **TUI**: in vim, a key or sequence that matches nothing does nothing and clears the pending count or operator — it used to run whatever its last key meant (`guu` undid twice, an unknown `g` chord ran its second key). `Ctrl` and `Alt` must match exactly (`Ctrl-A` no longer acts as `a`).
- **TUI**: in Standard mode `Ctrl-E` no longer closes the file tree (`Ctrl-B` toggles it), and a capital `R` no longer runs a block in BLOCKS view.

## [0.4.15] - 2026-11-30

### Added

- **TUI**: renaming a block's alias in block settings (`gs` / `Alt-,`) renames every ref to it in the note, in blocks and prose, through httui-lsp, and one undo reverts both; in BLOCKS view the refs change when the draft is saved (Ctrl-S). Without the server only the fence changes and the status says so.
- **TUI**: `{{$prev.path}}` works at run time — the previous aliased block above, its response as the root (`{{$prev.body.id}}`) — and runs that block first when it hasn't run yet.
- **TUI**: Ctrl-Space opens completion in standard mode too (remappable as `trigger_completion`).
- **TUI**: shell block results are saved like HTTP and DB ones — after reopening, the block shows its last output and `{{alias.stdout}}` resolves without running it again (only while the command, cwd and the env values it references are unchanged). Shell runs show up in the block's run history (`gh` / `Alt-H`) and get the sidebar status dot.

### Changed

- **TUI (breaking)**: refs to a block's result use the `response` envelope, as in the desktop: `{{req.response.body.id}}`. The short form `{{req.body.id}}` / `{{req.status}}` no longer resolves; a run that uses it stops and names the fix (`use {{req.response.body.id}}`), and the editor underlines it with the same hint. Bare `{{alias}}`, DB `{{q.response.<col>}}` and shell `{{sh.stdout}}` are unchanged.
- **TUI**: the editor's language features now come from httui-lsp, the language server the desktop already uses, in DOC and BLOCKS view: `{{ref}}` and SQL completion (with the same ranking and typo tolerance), hover on a ref (`K` / `Alt-K`), syntax colors, and error underlines (an unknown alias, a field missing from the last response). The TUI's own copies of that logic are gone, so both apps show the same answers. Release bundles ship the server; a dev build finds it through `HTTUI_LSP_BIN` or `PATH`. Without it, blocks show plain text and completion stays quiet (a manual trigger says the server isn't ready).
- **TUI**: block cards in DOC show the block's text as written, colored by the server, whether or not the cursor is on them; the formatted HTTP view is gone.
- **TUI**: with the bundled httui-lsp, hover on an environment variable shows its value and environment (secrets stay hidden) and works on refs in prose too; ref completion shows each field's last value (`42`, `Array(12)`) and offers array indices (`items.0`); an unknown `{{VAR}}` is underlined while an environment is active; JSON request bodies, `?k=` / `&k=` lines and `#` comment lines are colored again; legacy `connection_id=` fences get SQL completion.
- **TUI**: the BLOCKS "used by" footer lists the lines of the same note that reference the block. It used to search other notes, whose refs can never reach it (a ref only sees blocks above it in its own note).
- **TUI**: themes gain syntax colors (`syntax_keyword`, `syntax_string`, `syntax_number`, `syntax_function`, `syntax_variable`, `syntax_property`, `syntax_type`) and `error_line_bg`, all overridable in `[palette]`.
- The `httui-core` pin moves to v0.1.3, which adds the shared language-server client the desktop's bridge now uses too; release bundles ship httui-lsp 0.2.8.

### Fixed

- **TUI**: a note changed on disk by another program reloads in every tab and split that shows it, not only the focused one — a background copy used to keep the old text, and saving it overwrote the change. Copies with unsaved edits are never touched: when one is on screen the TUI asks whether to reload and drop the edits or keep them (then saving wins), in both editor profiles. A reload keeps the cursor where it was. `:e` / `:e!` without a file name reload the current note.
- **TUI**: Up/Down keep the caret's column, also across shorter lines, in prose and inside blocks (they used to jump to the start of the line).
- **TUI**: the completion popup opens above the caret when there's more room there, instead of squeezing to one row near the bottom of the screen; a block line that got shorter (after an undo) no longer stays scrolled sideways.
- **TUI**: switching environments updates the colors and warnings of `{{VAR}}` refs right away, without an edit.
- **TUI**: results of DB writes (`INSERT … RETURNING`), EXPLAIN and runs under a connection override are recorded, so refs to them complete and hover; a write's result comes back on reopen (it still runs every time).
- **TUI**: in BLOCKS view, the hover opens under the focused field instead of over it, and the "used by" footer always describes the block on screen (it could show the previous block's refs, or none while another block had unsaved edits).
- **TUI**: response bodies are colored from the theme, and JSON `true` / `false` / `null` look the same in requests and responses.
- **TUI**: End inside a block puts the caret after the last character in standard mode and vim INSERT; typing after End used to land before it.
- **TUI**: an unsaved edit in BLOCKS stays with its block. Moving to another block and editing there now asks to save the first one (Ctrl-S) — it used to show the first block's values in the other block's fields and save them into the wrong block.
- **TUI**: in standard mode, `r` and `.` typed into an open BLOCKS field are typed, not taken as run / cancel, so `{{alias.` can be written there.
- **TUI**: non-ASCII text (`ñ`, emoji) in a focused block no longer renders garbled.
- **TUI**: a block card's run hint shows the key for your profile and remaps (`Alt-R`, `r`, …); its footer fits an 80-column terminal by shortening hints and long paths; opening a confirm no longer leaves blank rows in the card.
- **TUI**: a cancelled shell run no longer shows or keeps a secret value that arrived split across two output chunks — partial output is masked again before it is displayed or saved.

- **TUI**: saving a note no longer rewrites it — an unedited note is written back byte for byte, keeping the blank lines around blocks and the final newline (they were dropped on every `:w`, Ctrl-S and exit). Opening a note with an unclosed block fence no longer crashes.
- **TUI**: edits inside a block can be undone and redone like prose (Ctrl-Z / Ctrl-Y, vim `u` / Ctrl-R), and undoing back to the saved text clears the unsaved marker, so `go` opens BLOCKS view again.
- **TUI**: an Alt chord with no binding no longer types its letter into the note, a field or a prompt; and shifted chords such as `Alt+)` / `Alt+(` (switch multi-statement results) work in terminals using the kitty keyboard protocol (Ghostty, kitty, WezTerm, Rex).
- **TUI**: a `{{VAR}}` that doesn't resolve says when no environment is active and how to pick one; block settings report only the fields that changed; a shell block without `cwd=` points to block settings; the standard-mode help lists Ctrl-C to quit.
- **TUI**: pickers and popups fit small terminals — they widen to show their key hints and drop whole hints instead of cutting words; the open-vault picker shows the end of a long path; Settings › Editor describes the selected mode; the welcome screen's cards have equal widths.

## [0.4.14] - 2026-11-30

### Added

- **TUI**: shell blocks. A ```` ```shell alias=pods cwd=~/infra ```` fence runs its body as a command through your `$SHELL` (with your rc file, so aliases work), in DOC and BLOCKS view, from the same `r` / `Alt-R` as other blocks. `cwd=` is required (`~`, absolute, or relative to the vault root); `timeout=` (ms) and `output=json|text` are optional.
  - Output streams in live under `Output` (JSON formatted and colored when stdout is JSON, otherwise the text with its terminal colors), `Stderr` and `Raw` tabs, with `exit 0 · 1400ms` (or the failure, timeout or cancel) beside them; `.` / Ctrl-C cancels the whole process group.
  - `{{refs}}` reach the command as environment variables, never as text pasted into it, so a value with `;` or `$(...)` is never executed; secret values are masked in the output.
  - The first run of each command in a session asks before running it; a shell block never runs on its own as another block's dependency. Commands get no terminal or stdin, so interactive programs (vim, ssh prompts) don't work.
  - The sidebar names these blocks `SH`.
- **TUI**: `n` on a file or block in the BLOCKS sidebar asks for the block type, in a picker beside the cursor, and opens the new block in the pane; it lands right after the block under the cursor, or at the end of the file. The block picker (also `/` and `gN` in DOC) lists one entry per type — HTTP, SQL, Shell — instead of HTTP GET / HTTP POST / SQLite; the method, connection or cwd is set in the block.
- **TUI**: block settings (`Alt-,` / `gs`) on an HTTP block start with a `Method` selector — ←/→ (or Space) steps through GET, POST, PUT, PATCH, DELETE, HEAD, OPTIONS and Enter saves. In BLOCKS view the settings now apply to the selected block (not the DOC cursor's) and save into its draft like any other edit; in DOC they rewrite the fence, so the change is visible and saved.
- **TUI**: the Params tab of an HTTP block's Request card in BLOCKS view is reachable and editable: Tab / Shift-Tab step Params → Headers → Body, and its rows work like Headers — Enter / `i` edits a key or value, `o` adds a row, `d` deletes (after asking), Space turns one off. The saved fence writes them as the URL's query.
- **TUI**: block settings also hold the block's `Alias` (first field, every block type; letters, digits, `_`, `-`, unique in the note, blank removes it), and open on shell blocks with `Cwd`, `Timeout` and `Output` (auto / json / text). `ga` and its alias prompt are gone — rename a block from `gs` / `Alt-,`.
- **TUI**: popups about a block — settings, run history, export picker, SQL completion, and the confirm before a shell run, a DB mutation or a row delete — open in the focused pane when the editor is split: in BLOCKS right under its block header, in DOC beside the block (they used to land at the editor's left edge or top). `Alt-,` in BLOCKS targets the selected block even when the pane was just split.
- **TUI**: block settings also choose a DB block's `Connection` (from the vault's connections) and every block's `Display` (auto / input / split / output). `gd` and the `Ctrl-L` connection picker are gone; connections are still deleted from the connections page (`gC` / `Alt-P`).
- The `httui-core` pin moves to v0.1.2, which adds the shell fence and executor.

### Fixed

- **TUI**: confirming a run asked from inside a BLOCKS field being edited (`r` in vim NORMAL, `Alt-R`) now runs it — `y` / Enter used to close the prompt and do nothing. Covers the shell run prompt and the DB unscoped UPDATE/DELETE prompt.

## [0.4.13] - 2026-11-30

### Added

- **TUI**: the terminal window title reads `httui` while it runs, so the terminal tab says which app is open. Quitting gives the title back: terminals with a title stack (xterm, Ghostty, kitty, iTerm2, WezTerm) get the previous title again, and the others clear it so the tab falls back to its default name.

## [0.4.12] - 2026-11-30

### Fixed

- **TUI**: SQL and `{{ref}}` autocomplete find tables, columns, block aliases, env variables and response keys by any word of the name, not only its start, and forgive typos: `sett` and `sttings` both offer `user_settings`, `setitngs` still finds it. The closest matches come first (the name's start, then a word inside it, then anywhere, then near misses). SQL keywords still match by their start only.

## [0.4.11] - 2026-11-30

### Fixed

- **TUI**: Settings can be opened from BLOCKS view. There the cursor always sits on a block, so `Alt+,` only opened the block's settings; pressing it again in the block settings now opens httui's Settings, and the block settings footer shows the key (`Alt-, httui settings`, or your remap).

## [0.4.10] - 2026-11-29

### Added

- **TUI**: the sidebar ends with the vault's connections and the active environment's variables, like the desktop sidebar: up to three of each with the total count; connections show their driver as a colored code (`PG`, `MY`, `SL`) and a red `PROD` when the name says so, variables show their key colored like a `{{ref}}` and their value (secrets masked); under headers that show the key opening each page for editing (`Alt-P` connections, `Alt-I` variables, or your remap). It shows beside DOC and BLOCKS panes and steps aside when the sidebar is too short.

## [0.4.9] - 2026-11-29

### Changed

- **TUI**: modal footers list their keys like the BLOCKS status bar (key, then a muted label), from one table of modal keys, instead of bright colored chips; lists and pages show `Esc/q close`.
- **TUI**: one highlight marks the active item wherever focus is: the selected row of the sidebar and of every list in a modal (pickers, Settings, the variables and connections pages, git pages, completion), a block's active sub-tab in BLOCKS view and the active result tab in DOC view all use the lifted background with accent bold text, instead of a different color or a `▶` / `▸` marker per surface. A list without focus keeps its selected row in bold text with no fill. With the terminal-native theme the highlight uses the terminal's reverse video.
- **TUI**: every modal and popup uses one panel look: the lifted background of the focused BLOCKS region (the new default of the `popup_bg` palette slot in all four themes), a rounded border in the border color and an accent title, instead of pure black panels with a different bright border per modal.
- **TUI**: in BLOCKS view the last run's summary (`● 201 Created · 318ms · 2.1kb`, `● 3 rows · 12ms`) sits at the right end of the response / result tab row, next to the result, colored by outcome (5xx and errors in red). The block header keeps the alias, method, URL and `▶ Run`.
- **TUI**: BLOCKS view sub-tabs say what they hold: `Params 1  Headers 2  Body json` on the request, `Headers 4  Cookies 1` on the response; empty tabs are dimmed.
- **TUI**: the focused region in BLOCKS view is lifted on its own panel background in every theme (new `region_focus_bg` palette slot), and only its active sub-tab is highlighted; the other regions' active tab is underlined.
- **TUI**: the BLOCKS view status bar hints the keys for the current state (`Tab region  Enter edit  r run  gt result tab  go doc  g? help` while navigating; `i insert  Esc done  Ctrl-S save` while editing), following vim / standard mode and any keymap remap.
- **TUI**: BLOCKS sidebar rows show the block's HTTP method in its color (`POST login`) or `SQL`, with a dot for the last run (green 2xx, amber 3xx/4xx, red 5xx or error) from the run history and the open panes; the tab bar names blocks the same way.
- **TUI**: DB result tables list column names only: type labels showed on some columns and not others, depending on width and driver. Empty BLOCKS panes and not-yet-run results show a centered hint with the run key (`press r to run`, or your remap).
- **TUI**: in BLOCKS view a wide pane shows the request (or query) and its response side by side; a narrower pane stacks them, with the body / query editor starting at 5 lines and growing as you type, up to half the pane, instead of a fixed half-and-half split. Settings → Editor sets the width where panes switch to side by side (or turns it off), the editor's starting height and its maximum height (`Enter` steps forward, `-` steps back).
- The TUI, the desktop app and the MCP server share one `httui-core` version, pinned by release tag, so they can no longer drift apart.

### Fixed

- **TUI**: every modal closes with `Esc`, `Ctrl-C` or `q`. `q` is still typed into a query or prompt line, a form field being edited and a key rebind; in vim the DB row and HTTP response detail views close on `Esc` / `q` once no command is pending (standard mode keeps `Ctrl-C` there for copy).
- **TUI**: BLOCKS view shows a request's query parameters: with the URL line focused, the request card opens a `Params` tab (read-only; edit them on the URL or in DOC view).
- **TUI**: a block opened from the sidebar in a new BLOCKS tab shows its last result instead of "no response" until it runs again.
- **TUI**: `Enter` on a sidebar block that is already open in another BLOCKS tab of the pane switches to that tab instead of opening a duplicate.
- **TUI**: the Settings page saves to the config file the TUI was started with (`--config`) instead of always writing the default `~/.config/httui/config.toml`.
- **TUI / Desktop**: on macOS a new release asks for the keychain password once instead of once per secret or connection: all secrets now live in one keychain item ([httui-core v0.1.1](https://github.com/httuicom/httui-core/releases/tag/v0.1.1)). The first launch after the update still asks once per secret, one last time, while each one is copied over. Choose "Always Allow".

## [0.4.8] - 2026-11-29

### Added

- **TUI**: DOC and BLOCKS are now per pane, so a note and one of its blocks can sit side by side. On a block in DOC, `go` (`Alt-O` in standard mode) shows it in BLOCKS in the same pane and `gO` (`Alt-V`) opens it in a new pane to the right; from a BLOCKS pane the same keys go back to the block's place in the note. The sidebar follows the focused pane (files beside DOC, blocks beside BLOCKS) and the session remembers each pane's view.
- **TUI**: `httui update` installs the latest release from the terminal, without opening the desktop app. It replaces the macOS `.app` bundle or the AppImage in place, or hands the `.deb` / `.rpm` to `dpkg` / `rpm` through `sudo`. Downloads are checked against the desktop updater's signing key before anything is installed. `httui update --check` only reports whether a newer release exists, and `--force` reinstalls the current release. Other installs (Windows, `cargo install`, source builds) get a link to the release page.

### Changed

- **TUI**: `Alt-M` flips only the focused pane between DOC and BLOCKS instead of the whole window.

### Fixed

- **TUI**: saving a note (`:w`) or a block (`Ctrl-S`) reloads the other panes showing the same note, keeping their cursor; panes with unsaved edits keep them and the status bar warns.
- **TUI**: the response of a POST / PUT / PATCH / DELETE request is kept like a GET's, so reopening the note shows the block's last result instead of an empty response.

## [0.4.7] - 2026-11-29

### Changed

- **TUI**: running a block always executes it. Saved results are only used to show each block's last result when a file is reopened; they are no longer served instead of running the query.
- **TUI**: `gt` / `gT` on the result region of a block in BLOCKS view cycle Result / Messages / Plan / Stats instead of switching buffers.
- **TUI**: every modal form field — env and variable forms, env clone, connection form, vault create / clone, pending secrets and block settings (`gs`) — is edited with the same input as BLOCKS view fields: vim motions and operators (`dd`, `cw`, `0` / `$`, `u`, visual…) or the standard-mode keys, with long values scrolling inside the field. In vim mode `Esc` first returns to NORMAL and `j` / `k` move between fields; `Esc` in NORMAL closes the form.

### Fixed

- **TUI**: a block card scrolled past the top or bottom edge of the editor is clipped like text instead of being squeezed into a smaller box that re-flows on every scroll step.
- **TUI**: `httui --version` and the status bar report the released version instead of `0.1.0`.
- **TUI**: the status bar no longer marks the note as modified, or reports 0 blocks, while a form field is being typed in.
- **TUI**: the help modal (`g?`) lists the variables & environments page (`gV` / `Alt-I`) and the connections page (`gC` / `Alt-P`), shows `r` as the run key, and documents result tab and statement switching.

## [0.4.6] - 2026-11-29

### Added

- **TUI**: switch between the results of a multi-statement DB block (`SELECT …; UPDATE …; SELECT …`) with `g)` / `g(` in vim mode or `Alt+)` / `Alt+(` in standard mode (rebindable as `result_set_next` / `result_set_prev`). DOC and BLOCKS views show the same statement strip, a `Results (N)` tab and an `i/n` marker in the summary.
- **Desktop**: alias definition, references and rename for `{{refs}}` via the language server ([#97](https://github.com/httuicom/httui/pull/97)); secret env vars are flagged in the `{{ref}}` highlight ([#98](https://github.com/httuicom/httui/pull/98)).
- **Desktop**: crash viewer panel with global panic capture ([#100](https://github.com/httuicom/httui/pull/100)) and local, opt-in feature-usage telemetry dashboard ([#99](https://github.com/httuicom/httui/pull/99)).
- **Desktop**: grammar-driven HTTP fence highlighting ([#90](https://github.com/httuicom/httui/pull/90), [#91](https://github.com/httuicom/httui/pull/91)); `httui-lsp` ships on Windows ([#89](https://github.com/httuicom/httui/pull/89)).

### Changed

- **TUI**: the session is restored in full on reopen — every tab, pane split, open document, cursor and scroll position, in both DOC and BLOCKS views. It is saved continuously (so closing the terminal or `kill` still restores) to `tui-session.toml` next to `user.toml`; the old `tui_view_state` entries in `user.toml` are no longer read.
- **TUI**: auto-closing pairs follow nvim-autopairs — they now apply in prose too (an apostrophe after a word stays single), work while the SQL completion popup is open, and Enter between `{}`, `[]` or `()` opens an indented line. Enter keeps the current line's indentation.
- **TUI**: block templates (`gN`) pick a free alias (`db2`, `req3`, …) instead of always inserting `db1` / `req1`.
- **Desktop**: skip full-document rescans for tables and merge conflicts ([#94](https://github.com/httuicom/httui/pull/94)); httui-lang pinned to 0.2.7 ([#95](https://github.com/httuicom/httui/pull/95), [#96](https://github.com/httuicom/httui/pull/96)).

### Fixed

- **TUI**: running one DB block no longer makes its result show up in other blocks. Blocks are identified by position instead of alias, cached results are matched by content hash on reopen (the alias is only a fallback when unique), and a result finishing after you switched tab or pane lands in the document that ran it.
- **TUI**: multi-statement results are no longer stuck on the first statement — the table, row detail, export, row navigation and summaries follow the selected statement, and a leading mutation shows `N rows affected` instead of hiding the panel.
- **TUI**: loading more rows re-runs only the statement on screen; it used to re-execute the whole block, mutations included.
- **TUI**: the write confirmation, read-only guard and result cache inspect every statement — `SELECT 1; DELETE FROM t` now asks before running and is never served from cache.
- **TUI**: non-ASCII text in SQL (`'São Paulo'`) reaches the database intact.
- **TUI**: auto-closing pairs fired in vim insert mode inside block bodies only in theory — never in practice.
- **TUI**: the BLOCKS-view header shows HTTP status text, latency and size, and DB row/affected counts with elapsed time.

## [0.4.5] - 2026-06-11

### Added

- **TUI**: JSON request bodies are syntax-highlighted in the BLOCKS view — keys, strings, numbers, booleans and punctuation get the same colours the desktop response viewer uses, with `{{ref}}` chips painted on top. Applies while browsing and while editing.

### Fixed

- **TUI**: editing a body or SQL query taller than its BLOCKS-view region now scrolls vertically with the caret instead of clipping at the region's bottom — same cursor-follow behaviour the horizontal axis gained in 0.4.4.

## [0.4.4] - 2026-06-11

### Added

- **Desktop**: LSP-powered editor intelligence for `{{refs}}`. The bundled `httui-lsp` language server ([#78](https://github.com/httuicom/httui/pull/78)) now drives diagnostics, typed hovers with live value previews, and field completion inside HTTP/DB blocks ([#76](https://github.com/httuicom/httui/pull/76), [#77](https://github.com/httuicom/httui/pull/77), [#82](https://github.com/httuicom/httui/pull/82)). The ref grammar gains `{{$prev}}` and numeric path segments (`{{q.rows.0.id}}`) via httui-lang 0.2.1 ([#80](https://github.com/httuicom/httui/pull/80), [#81](https://github.com/httuicom/httui/pull/81)).
- **TUI**: horizontal scrolling follows the cursor. Long prose lines, request URLs and SQL pan the viewport instead of letting the caret walk off-screen — in the markdown editor, inside block bodies, in BLOCKS-view edit fields, and while typing in insert mode.
- **TUI**: IDE-style auto-closing pairs when typing code. `{`, `(`, `[` and quotes auto-close with the caret in between, typing the closer skips over it, and backspace inside an empty pair removes both. Applies only to block bodies and BLOCKS-view edit fields (prose is untouched); disable with `editor.auto_pairs = false` in `config.toml`.

### Changed

- **Desktop**: `{{ref}}` highlighting paints on first render via a lezer grammar — no more flash of unstyled text while the LSP warms up ([#83](https://github.com/httuicom/httui/pull/83)).
- **TUI**: the DB result table fills the available height of the BLOCKS-view result region instead of capping at 10 rows.
- **TUI**: the BLOCKS-view sidebar renders folders as a real tree — expandable directory nodes with indented children — instead of a flat list of paths.

### Fixed

- **TUI**: the Request card remembers its Headers/Body sub-tab. Leaving the card (or committing an edit with Esc) no longer snaps it back to Headers, and re-entering the band lands on the tab you left open. Re-activating the already-open block from the sidebar keeps your place instead of resetting it.
- **TUI**: sidebar tree expansion persists across sessions — folders and files you left open are re-opened on the next launch.

## [0.4.3] - 2026-06-08

### Fixed

- **Auto-update gap**: the desktop now self-links the `httui` terminal launcher into `~/.local/bin/httui` on launch. Users who upgraded from 0.4.1/0.4.2 via Tauri's in-app updater (which can't touch `/usr/local/bin`) get `httui` on `PATH` the next time they open the app, without re-running the installer. Idempotent and never overrides a working `httui` already on `PATH`.

## [0.4.2] - 2026-06-08

### Added

- **Distribution**: TUI ships in the same bundle as the desktop. Every release (`.dmg`, `.deb`, `.rpm`, `.msi`) now contains `httui-desktop`, `httui-tui`, and a unified `httui` launcher. Running `httui` in a terminal opens the TUI; `httui desktop` opens the desktop app; double-clicking the `.app`/`.exe` keeps opening the desktop directly. The Homebrew cask symlinks `httui` into `/usr/local/bin` automatically; `.deb`/`.rpm` install all three to `/usr/bin/`. Local install adds `make install-tui` for the symlink. See `docs/RELEASE.md §7a`.
- **TUI**: full git surface inside the terminal — `Ctrl+G` opens a right-side git panel mirroring the desktop's SCM column. Status (UNSTAGED/STAGED file lists), commit form with `{{notes}}/{{count}}/{{date}}` template (shared with desktop via `user.toml [ui].git_commit_template`), 1-click Sync (`Ctrl+Enter`, stage→commit→pull `--ff-only`→push) with a confirm modal when the branch has no upstream, branch picker (`Ctrl+B`), full-screen log + diff viewer (`Ctrl+L`), 3-way conflict resolver (`Ctrl+R`, `1`/`2`/`3` pick base/ours/theirs), share URL (`Ctrl+Y` copies HTTPS), amend toggle (`Ctrl+A`), and conflict-marker highlighting in the editor.
- **TUI**: status bar shows the current branch + ahead/behind chip permanently when the vault is a git repo.
- **TUI**: in-app Settings page (`Alt+,`) — rebind keymaps, pick a theme (3 presets + per-color overrides in `config.toml`), toggle vim ↔ standard mode. ([#61](https://github.com/httuicom/httui/pull/61))

## [0.4.1] - 2026-05-21

Maintenance release: installer, offline fonts, bug fixes.

### Added

- **One-line installer** — `curl -fsSL https://httui.com/install.sh | sh` installs the latest macOS or Linux build.

### Changed

- **Self-hosted fonts** — fonts are bundled instead of fetched from the Google Fonts CDN; the app now works fully offline.

### Fixed

- **Editor** — leaked focus listeners when switching files or toggling vim.
- **HTTP block** — visible flash from the body editor reconfiguring on every blur in form mode.
- **Connections** — save failures in the new-connection modal now show an error instead of failing silently.

### Added

- **TUI**: standard (non-modal) edit mode is now the default profile — arrow keys move the cursor, `Ctrl+Z/Y` undo/redo, `Ctrl+C/X/V` copy/cut/paste, `Home/End/PageUp/PageDown` navigate, `Shift+arrow`/`Shift+Home`/`Shift+End` extend selection, `Ctrl+S` saves. Users can edit without any knowledge of vim. `Ctrl+Shift+X` runs EXPLAIN on the focused DB block (vim still uses bare `Ctrl+X`).
- **TUI**: vim mode is now opt-in via `editor.mode = "vim"` in the config — the modal vim engine is preserved unchanged for users who prefer it.
- **TUI**: `Ctrl+Shift+M` hot-toggles between standard and vim at runtime, in any mode (Normal/Insert/Visual/Cmdline/Search), without restarting. Transient input state (vim pending operators, standard selection anchor) is reset on toggle.
- **TUI**: auto-save (1s debounce after the last edit) in standard mode, plus an unconditional flush before quit so nothing is lost on `:q` or `Ctrl+C` shutdown.
- **TUI**: inspectable keymap data layer (`input::map`) — every chord-to-Action binding for the standard profile lives in a single table; the vim profile's flat chords are listed documentary-style. Foundation for the Settings keymap UI in V9.
- **TUI**: `/` in standard-mode prose opens the block-template picker (HTTP GET, HTTP POST JSON, SQLite query). Vim keeps the `gN` chord; both routes land on the same picker. Pressing Enter on a template splices the fence at the cursor and the parser promotes it to a block.
- **TUI**: Variables + Environments management surface (`Alt+i` / `gV`) — master-detail page with the envs sidebar and a per-env vars table. Create/rename/delete envs and vars in place, toggle `is_secret` (values masked as `••••` in the list, raw in edit), `c` clones an env with a per-variable checkbox to pick which keys to copy. Reads/writes `<vault>/envs/*.toml` via `httui_core::EnvironmentsStore`; secret values are stored in the OS keychain.
- **TUI**: numeric shortcuts `1`-`9` activate the env at that position from either the `gE` picker or anywhere in the Variables/Envs page (regardless of which pane is focused). After activating, focus lands on the new env's vars so the user can edit values right away.
- **TUI**: per-variable "Used in N" panel — the Variables page shows where the selected var (`{{KEY}}` or `{{KEY.path}}`) is referenced across every `.md` in the vault, with file:line and a snippet. Powered by `httui_core::var_uses`.
- **TUI**: empty-state on first run — when no vault is registered the binary opens a ratatui screen with three cards (Open / Clone / Create) instead of a stdin prompt. Open browses a directory tree by keyboard, Clone runs `git clone` into a chosen parent, Create scaffolds a fresh vault with `git init`. The chosen vault is persisted and the workbench opens normally.
- **TUI**: pending-secrets first-run modal — when switching to a vault whose `{{keychain:X}}` references have no entry in the OS keychain, a modal lists each missing key with an inline input. Enter saves to the keychain, `s` skips (leaving the badge on the status bar), Esc dismisses. A "⚠ N pending" badge surfaces remaining items and can reopen the modal.
- **Build**: `commit-msg` git hook enforces the project commit style (subject only, ≤72 chars, no internal planning vocabulary, no AI-assistant attribution). Install with `make setup-hooks`.
- **TUI**: HTTP result panel renames the four legacy DB-shaped tabs to `Body / Headers / Cookies / Timing` and adds a fifth `Raw` tab that paints the response as the wire HTTP-message (status line + headers + blank + body). Cycle with `gt`/`gT` or `Tab`/`Shift+Tab`.
- **TUI**: HTTP body viewer now picks a highlighter from the `Content-Type` response header — JSON (existing), XML, HTML (basic), plain otherwise.
- **TUI**: HTTP requests stream through `execute_streamed`. The status bar shows live `↓ X kB · Y s` while the body is being received, so multi-MB downloads no longer look frozen.
- **TUI**: Tab/Shift+Tab cycle the focused block's result-panel tab (Body→Headers→Cookies→Timing→Raw on HTTP, four tabs on DB). Per-block state — cycling one block no longer drags every other block's tab along.
- **TUI**: VarForm / EnvForm fields support inline cursor navigation — Left/Right/Home/End move the caret, Delete forward-deletes, Backspace continues to back-delete.
- **TUI**: per-connection session host/port override on the Connections page — press `o` to open the override form (prefilled with the connection's stored host/port), `O` to clear. Active overrides surface a `TEMP` amber badge in the sidebar and an amber "Session override (TEMP)" section in the detail pane. In-memory only — never persisted, disappears on restart. Cache is bypassed while an override is active (same SQL against staging vs prod won't share a cache slot).
- **TUI**: DB blocks that error now keep the error message inside the result panel (instead of only on the status bar that scrolls away on the next keystroke). Pressing Enter anywhere in the SQL body of an errored block opens the detail modal so the message can be navigated and copied.
- **TUI**: MySQL connections now negotiate `utf8mb4`, and numeric/decimal/timestamp/JSON columns decode into their natural JSON types instead of strings.
- **TUI**: `{{ref}}` autocomplete now opens inside HTTP blocks as well (it was DB-only). Typing `{{` lists upstream block aliases (with `cached`/`no result` hint) plus environment variable keys; filters as you keep typing. Same engine used by the SQL completion popup.
- **TUI**: `{{ref}}` placeholders are now highlighted (cyan/bold) in both HTTP and DB block bodies. When the last run failed because of an unresolved ref, that specific ref is painted red inline so the offending alias is visible without reading the status bar.
- **TUI**: running a block now auto-executes any upstream blocks it references that haven't run yet. Diamond chains (B and C both citing A) execute A once; cross-kind chains (HTTP→DB→HTTP) work. Errors abort the chain and surface the failing block; cached upstream blocks are skipped so re-runs only do the necessary work.

### Changed

- **TUI**: vault picker now exposes inline Create / Clone / Open sub-modals via `n` / `c` / `o` chords, replacing the previous `:set-vault <path>` ex-command-only path. The same widgets back the empty-state cards.

- **TUI**: Backspace at a segment boundary (start of a block's body, or start of any segment when the previous one has content) now crosses into the previous segment instead of bailing silently. The buffer behaves like a flat rope: deleting the boundary `\n` merges segments, and if the deletion makes a block's fence stop parsing the block is automatically demoted to plain prose so the renderer shows the text. Undo coalesces a run of cross-boundary deletes into a single step, same as in-segment deletes.
- **TUI**: input routing now goes through an explicit focus stack (`input::scope`). Modals/popups/pickers consume keys by default; unmapped keys never leak to the editor underneath. Replaces a flat priority-ordered chain that allowed Tab and other "universal" actions to fire through an open modal.

### Fixed

- **TUI**: HTTP block method badge no longer offsets the cursor — typing on the URL line previously landed two columns off because the badge rendered wider than the source text.
- **TUI**: keys typed inside an open modal no longer reach the editor behind it (e.g. Tab inside a form switching the editor's tabs).
- **TUI**: arrow keys move the cursor inside the row-detail / response-detail modals when running in standard profile (previously only vim motions were routed there).
- **TUI**: vim visual operators inside the read-only detail modals stay read-only — `va{d` selects but cannot delete; `va{y` still yanks normally.
- **TUI**: opening the `{{` autocomplete inside a block no longer collapses the block from raw view back to its compact display — the popup is a passive overlay so the user keeps typing into the source.
- **TUI**: vim `o` (open below) on the fence closer row now opens a new body line inside the block instead of appending a line outside the fence.
- **TUI**: editing the opening ``` fence into a state that no longer parses (e.g. inserting characters before the backticks) now dissolves the block back to plain prose so the renderer reflects the buffer.
- **TUI**: `{{ref}}` highlight survives the SQL number-token fragmentation — a placeholder like `{{a.response.results.0.rows.0.id}}` now renders as a single cyan span even though the SQL highlighter slices the `0`s as numbers.

## [0.4.0] - 2026-05-18

First public release. httui is a git-native, local-first desktop
markdown editor with executable HTTP and DB blocks inline in
documents and an embedded Claude chat assistant. Vaults are plain
`.md` files plus a `.httui/` sidecar — no proprietary store, no
account.

Distribution: macOS `.dmg` (unsigned), Windows `.msi` / `.exe`,
Linux `.deb` / `.rpm` / AppImage, a Homebrew cask, and a winget
manifest. In-app auto-update is served from GitHub Releases;
pre-releases are opt-in under Settings → General.

### Added

- **Executable HTTP & DB blocks** — run requests and queries inline in markdown documents; chain blocks with `{{ref}}` and the positional `{{$prev.path}}` reference.
- **Claude chat assistant** — embedded assistant with MCP tools, image attachments, and per-session permissions.
- **Git integration** — a collapsible Source Control side panel and a full Git pane-tab: stage / commit, one-click Sync (commit → pull → push), branch switcher, merge-conflict resolution, commit-message templates, history with inline diffs, and share-via-repo URLs.
- **Vault flow** — empty-state Open / Clone / Create cards; a first-run scan prompts for keychain secrets the vault references but the machine lacks.
- **Connections page** — master-detail view with live status, latency, schema preview, and "used in runbooks" navigation.
- **Variables & Environments pages** — a cross-environment variable grid with secret reveal and session overrides, plus environment cards with clone / rename / delete.
- **Quick popovers** — ⌘E environment switcher, connection quick-edit, `{{var}}` inspector, and ⌘⇧V new-variable — none of which steal editor focus.
- **DocHeader** — a card above the editor with the title, abstract, tags, pre-flight checks, and document metadata.
- **Workbench shell** — a new top bar, sidebar (Files / Connections / Variables), and an interactive status bar.
- **File-backed configuration** — connections, environments, and UI preferences live in plain TOML files, with `*.local.toml` overrides and a watcher that picks up external edits.
- **Vault migration** — converts a legacy SQLite vault to the file-based layout (backs up first, idempotent, with a dry-run preview).
- **File conflict detection** — externally modified files surface a banner with Reload / Keep Mine choices.

### Changed

- **HTTP block storage** — request bodies are stored as HTTP-message text inside an `http` fenced code block; legacy JSON-bodied blocks are still parsed on read.
- **Performance** — large response bodies render in a read-only editor instead of blocking the webview, and the HTTP executor caps response bodies at 100 MB.

### Removed

- **TipTap editor and the E2E block** — superseded by CodeMirror 6 and the HTTP block.
- **Top-bar "Run all" button, the editor toolbar, and heading auto-numbering** — dropped as redundant.
- **Web-app and Docker self-host** — explicitly out of scope.

### Fixed

- **Unreadable push errors** — git push rejections (protected branch, non-fast-forward, auth) now show a readable summary instead of raw git stderr.
- **Invisible merge conflicts** — a conflicted vault no longer reports "working tree clean"; the git panel parses unmerged entries and shows the resolver.
- **Markdown round-trip** — `http` and `db-*` fenced blocks survive the CodeMirror parser / serializer cycle without corruption.
- **HTTP headers** — invalid header names produce a clear error instead of a generic `reqwest` builder error.
- **HTTP cancel** — cancelling mid-body returns a clean result rather than partial bytes.
- **Chat auto-save** — auto-save is suppressed while an `update_note` tool call is in flight, driven by tool events instead of timeouts.

### Security

- **Secrets in the OS keychain** — connection passwords and `is_secret` variables are stored in the system keychain, with only a sentinel reference in config files; plaintext fallback applies only when the keychain is unavailable.
- **SQL injection guard** — `{{ref}}` references in SQL blocks are always converted to bind parameters, never string-interpolated.

[Unreleased]: https://github.com/httuicom/httui/compare/v0.4.1...HEAD
[0.4.1]: https://github.com/httuicom/httui/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/httuicom/httui/releases/tag/v0.4.0
