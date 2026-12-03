//! Keys that are not remappable, listed so the Settings page and the
//! help modal show every key the app reacts to.

use super::{Builtin, Category as C, Ctx};

const VIM_WHY: &str = "Vim grammar: built in so motions, operators and counts compose";
const TREE_WHY: &str = "Sidebar navigation keys are built in";
const DIALOG_WHY: &str = "Keys inside pickers and dialogs are built in";
const GIT_WHY: &str = "Git panel keys are built in";
const ESC_WHY: &str = "Esc always cancels or leaves the current mode";

const fn vim(label: &'static str, desc: &'static str, keys: &'static [&'static str]) -> Builtin {
    Builtin {
        label,
        desc,
        category: C::VimGrammar,
        ctx: Ctx::EDITOR,
        std: &[],
        vim: keys,
        why: VIM_WHY,
    }
}

const fn tree(label: &'static str, desc: &'static str, keys: &'static [&'static str]) -> Builtin {
    Builtin {
        label,
        desc,
        category: C::FileTree,
        ctx: Ctx::TREE,
        std: keys,
        vim: keys,
        why: TREE_WHY,
    }
}

const fn dialog(label: &'static str, desc: &'static str, keys: &'static [&'static str]) -> Builtin {
    Builtin {
        label,
        desc,
        category: C::Dialogs,
        ctx: Ctx(0),
        std: keys,
        vim: keys,
        why: DIALOG_WHY,
    }
}

const fn git(label: &'static str, desc: &'static str, keys: &'static [&'static str]) -> Builtin {
    Builtin {
        label,
        desc,
        category: C::Git,
        ctx: Ctx(0),
        std: keys,
        vim: keys,
        why: GIT_WHY,
    }
}

/// Stops a running block; checked before any other key.
pub const CANCEL_RUN: Builtin = Builtin {
    label: "Cancel running query",
    desc: "Stop the query or request that is running",
    category: C::Blocks,
    ctx: Ctx(0),
    std: &["esc"],
    vim: &["ctrl+c"],
    why: "Checked before every other key so a run can always be stopped",
};

static BUILTINS: &[Builtin] = &[
    // Vim grammar.
    vim(
        "Move",
        "Left / down / up / right",
        &["h", "j", "k", "l", "left", "down", "up", "right"],
    ),
    vim(
        "Word motions",
        "Next word / previous word / word end / previous word end; capitals: WORDs",
        &["w", "b", "e", "g e", "W", "B", "E", "g E"],
    ),
    vim(
        "Line motions",
        "Line start / first non-blank / line end / last non-blank / column N",
        &["0", "^", "$", "home", "end", "g _", "|"],
    ),
    vim(
        "Line down / up",
        "First non-blank N lines down (also Enter) / up / N-1 lines down",
        &["+", "-", "_"],
    ),
    vim(
        "Wrap left / right",
        "One character back / forward, crossing lines",
        &["backspace", "space"],
    ),
    vim(
        "Paragraph / sentence",
        "Next / previous blank line; next / previous sentence",
        &["}", "{", ")", "("],
    ),
    vim(
        "Matching bracket",
        "The bracket matching the next one on the line; with a count: N% of the note",
        &["%"],
    ),
    vim(
        "Screen lines",
        "Top / middle / bottom line on screen",
        &["H", "M", "L"],
    ),
    vim(
        "Document start / end",
        "First line / last line (with a count: line N)",
        &["g g", "G"],
    ),
    vim("Half page", "Half page down / up", &["ctrl+d", "ctrl+u"]),
    vim(
        "Find character",
        "Find / till a character forward or back; ; and , repeat",
        &["f", "F", "t", "T", ";", ","],
    ),
    vim(
        "Operators",
        "Delete / change / yank + a motion or text object; doubled = whole line",
        &["d", "c", "y"],
    ),
    vim(
        "Text objects",
        "After an operator or in visual: inner / around {w W s p t ( [ { < \" ' `}",
        &["i{obj}", "a{obj}"],
    ),
    vim(
        "Insert",
        "Insert at cursor / after / line start / line end / new line below / above",
        &["i", "a", "I", "A", "o", "O"],
    ),
    vim(
        "To line end",
        "Delete / change to line end, yank the line",
        &["D", "C", "Y"],
    ),
    vim(
        "Delete character",
        "Delete under / before the cursor",
        &["x", "X"],
    ),
    vim(
        "Substitute",
        "Change the character / the whole line",
        &["s", "S"],
    ),
    vim("Visual", "Visual characterwise / linewise", &["v", "V"]),
    vim(
        "Reselect visual",
        "Select the last visual region again",
        &["g v"],
    ),
    vim("Paste", "Paste after / before the cursor", &["p", "P"]),
    vim(
        "Undo / redo",
        "Undo the last change / redo it",
        &["u", "ctrl+r"],
    ),
    vim("Repeat change", "Repeat the last change", &["."]),
    vim(
        "Search",
        "Search forward / backward (vim regex, /pat/e offsets), next / previous match",
        &["/", "?", "n", "N"],
    ),
    vim(
        "Search word",
        "Word under the cursor forward / backward; with g: also inside words",
        &["*", "#", "g *", "g #"],
    ),
    vim(
        "Select match",
        "Select the next / previous match; after an operator, act on it",
        &["g n", "g N"],
    ),
    vim(
        "Join lines",
        "Join with the next line (with a count: N lines) / without spaces",
        &["J", "g J"],
    ),
    vim(
        "Replace",
        "Replace the character (with a count: N) / overwrite until Esc",
        &["r{char}", "R"],
    ),
    vim(
        "Case",
        "Toggle the character's case / toggle, lower, upper + a motion (doubled: line)",
        &["~", "g ~", "g u", "g U"],
    ),
    vim(
        "Indent",
        "Shift right / left + a motion (doubled: line)",
        &[">", "<"],
    ),
    vim(
        "Surround",
        "Add around a motion or text object / the line, delete, change. ( [ { < add inner \
         spaces, ) ] } > don't; b brackets, q quotes, t tag, f function call, ? asks for \
         both parts, any other char is used as is. A count repeats the added parts or picks \
         the n-th surrounding outwards",
        &[
            "y s{motion}{char}",
            "y s s{char}",
            "d s{char}",
            "c s{old}{new}",
        ],
    ),
    vim(
        "Surround selection",
        "In visual mode: add a surrounding around the selection",
        &["S{char}"],
    ),
    vim(
        "Increment",
        "Add / subtract the count to the number at or after the cursor",
        &["ctrl+a", "ctrl+x"],
    ),
    vim(
        "Command line",
        "Ex commands (:w, :q, :e path, :42, :[range]s/re/rep/[gi] with % N,M .,$)",
        &[":"],
    ),
    vim(
        "Scroll to cursor",
        "Cursor line to center / top / bottom",
        &["z z", "z t", "z b"],
    ),
    vim(
        "Count",
        "Repeat the next motion or command N times",
        &["1…9"],
    ),
    vim(
        "Registers",
        "Register for the next delete / yank / paste: a-z (A-Z appends), 0-9, -, _ (discard), + and * (clipboard)",
        &["\"{reg}"],
    ),
    vim(
        "Marks",
        "Set mark a-z; jump to its line / exact spot (also after an operator); '' jumps back",
        &["m{mark}", "'{mark}", "`{mark}"],
    ),
    vim(
        "Macros",
        "Record keys into a register until q; play them back (with a count), @@ again",
        &["q{reg}", "@{reg}", "@@"],
    ),
    vim(
        "Insert a register",
        "In insert mode: type the contents of a register",
        &["ctrl+r{reg}"],
    ),
    vim("Quit", "Quit httui from normal mode", &["ctrl+c"]),
    Builtin {
        label: "Leave mode",
        desc: "Back to normal mode; cancel a pending command",
        category: C::VimGrammar,
        ctx: Ctx::EDITOR,
        std: &[],
        vim: &["esc"],
        why: ESC_WHY,
    },
    vim(
        "Insert-mode editing",
        "In insert mode: new line, delete, arrows; Ctrl+C leaves insert",
        &["Enter/Bksp/Del"],
    ),
    CANCEL_RUN,
    // BLOCKS view.
    Builtin {
        label: "Jump to region",
        desc: "Focus region N of the BLOCKS pane",
        category: C::BlocksView,
        ctx: Ctx::NAV,
        std: &["1", "2", "3", "4", "5", "6", "7", "8", "9"],
        vim: &["1", "2", "3", "4", "5", "6", "7", "8", "9"],
        why: "The digit is the region number",
    },
    Builtin {
        label: "Done editing field",
        desc: "Keep the edit and close the field (vim: from normal mode)",
        category: C::BlocksView,
        ctx: Ctx::EDIT,
        std: &["esc"],
        vim: &["esc"],
        why: ESC_WHY,
    },
    Builtin {
        label: "Next field (one-line)",
        desc: "On a URL / header / param cell, Enter and Tab move to the next one",
        category: C::BlocksView,
        ctx: Ctx::EDIT,
        std: &["enter", "tab"],
        vim: &["enter", "tab"],
        why: "One-line cells never take a newline",
    },
    // File tree.
    tree("Move", "Next / previous entry", &["j", "k", "down", "up"]),
    tree(
        "First / last entry",
        "Jump to the top / bottom of the tree",
        &["g", "G"],
    ),
    tree(
        "Open",
        "Open a note or a block, or expand a folder",
        &["enter", "l", "right"],
    ),
    tree(
        "Open in new tab",
        "Open the note or the block in a new tab",
        &["ctrl+enter"],
    ),
    tree("Collapse", "Collapse the folder", &["h", "left"]),
    tree(
        "Create / rename / delete",
        "Create, rename or delete the entry",
        &["a", "r", "d", "D"],
    ),
    tree("Refresh", "Re-read the vault from disk", &["R"]),
    tree(
        "Back to editor",
        "Return focus to the editor",
        &["esc", "ctrl+c"],
    ),
    tree(
        "Block rows (BLOCKS)",
        "New block / delete block / open in a split right / below",
        &["n", "d", "v", "s"],
    ),
    tree(
        "Reorder block (BLOCKS)",
        "Move the block up / down in its note",
        &["shift+up", "shift+down"],
    ),
    // Git panel.
    git("Commit", "Commit with the typed message", &["enter"]),
    git("Commit and sync", "Commit, pull and push", &["ctrl+enter"]),
    git("Branches", "Open the branch picker", &["ctrl+b"]),
    git("Log", "Open the commit log", &["ctrl+l"]),
    git(
        "Resolve conflicts",
        "Open the conflict resolver",
        &["ctrl+r"],
    ),
    git("Share", "Copy a link to the current file", &["ctrl+y"]),
    git("Amend", "Toggle amending the last commit", &["ctrl+a"]),
    git("Leave panel", "Back to the editor", &["esc", "ctrl+c"]),
    // Pickers & dialogs.
    dialog(
        "Move selection",
        "Next / previous item",
        &["j", "k", "down", "up"],
    ),
    dialog(
        "Confirm",
        "Pick the selected item / submit the form",
        &["enter"],
    ),
    dialog("Close", "Close the picker or dialog", &["esc", "q"]),
    dialog(
        "Next / previous field",
        "Move between form fields",
        &["tab", "shift+tab"],
    ),
    dialog(
        "Completion popup",
        "Next / previous suggestion, accept, dismiss",
        &["ctrl+n", "ctrl+p", "tab", "esc"],
    ),
    dialog(
        "Detail modal copy",
        "Copy the whole row / body (vim)",
        &["Y"],
    ),
];

pub fn builtins() -> &'static [Builtin] {
    BUILTINS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_builders_set_category_context_and_reason() {
        let v = vim("a", "b", &["x"]);
        assert_eq!(
            (v.category, v.ctx, v.why),
            (C::VimGrammar, Ctx::EDITOR, VIM_WHY)
        );
        assert!(v.std.is_empty());
        let t = tree("a", "b", &["x"]);
        assert_eq!(
            (t.category, t.ctx, t.why),
            (C::FileTree, Ctx::TREE, TREE_WHY)
        );
        assert_eq!(t.std, t.vim);
        let d = dialog("a", "b", &["x"]);
        assert_eq!((d.category, d.why), (C::Dialogs, DIALOG_WHY));
        let g = git("a", "b", &["x"]);
        assert_eq!((g.category, g.why), (C::Git, GIT_WHY));
        assert!(!builtins().is_empty());
        assert!(builtins().iter().any(|b| b.why == ESC_WHY));
    }
}
