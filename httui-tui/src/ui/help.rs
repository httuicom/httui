//! Keymap help modal — read-only listing of the chord vocabulary
//! grouped by section. Triggered by `g?` from normal mode; closed
//! by `Esc` / `q` / `Ctrl-C`.
//!
//! V1 is static: the list is hard-coded inside `SECTIONS`, not
//! derived from the parser. That's the right tradeoff at this
//! scale — adding a chord means editing one parser arm and one
//! help entry, both in the same crate. A future iteration could
//! introspect the parser if the surface grows past ~50 chords.

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::config::EditorMode;

/// One row in the help modal: the chord glyph (left column) and a
/// human description (right). Sections collect related rows under
/// a header line.
struct Entry {
    chord: &'static str,
    label: &'static str,
}

struct Section {
    title: &'static str,
    entries: &'static [Entry],
}

/// Hand-curated index of the chord vocabulary the dispatcher
/// understands today. Order is "what the user reaches for first"
/// rather than alphabetical — motions and tabs at the top, modals
/// next, system commands last.
const SECTIONS: &[Section] = &[
    Section {
        title: "Modes",
        entries: &[
            Entry {
                chord: "i / a / I / A",
                label: "enter insert (cursor / after / line-start / line-end)",
            },
            Entry {
                chord: "v / V",
                label: "visual char / visual line",
            },
            Entry {
                chord: "gv",
                label: "reselect last visual region",
            },
            Entry {
                chord: "zz / zt / zb",
                label: "scroll cursor to center / top / bottom",
            },
            Entry {
                chord: "Esc",
                label: "back to normal",
            },
            Entry {
                chord: ":",
                label: "ex command-line",
            },
            Entry {
                chord: "/  ?",
                label: "search forward / backward",
            },
            Entry {
                chord: "Ctrl-Space",
                label: "open completion (insert / standard)",
            },
        ],
    },
    Section {
        title: "Files & tabs",
        entries: &[
            Entry {
                chord: "Ctrl-E",
                label: "toggle file tree",
            },
            Entry {
                chord: "Ctrl-P",
                label: "quick-open file (fuzzy)",
            },
            Entry {
                chord: "Ctrl-F",
                label: "content search (FTS5)",
            },
            Entry {
                chord: "gt / gT",
                label: "next / prev tab",
            },
            Entry {
                chord: "<n>gt",
                label: "go to tab n",
            },
            Entry {
                chord: "gb",
                label: "tab picker (centered)",
            },
            Entry {
                chord: "Ctrl-W v / s",
                label: "split vertical / horizontal",
            },
            Entry {
                chord: "Ctrl-W h/j/k/l",
                label: "focus pane left/down/up/right",
            },
            Entry {
                chord: "Ctrl-W c",
                label: "close focused pane",
            },
        ],
    },
    Section {
        title: "Block operations",
        entries: &[
            Entry {
                chord: "r  (Alt-R)",
                label: "run block under the cursor",
            },
            Entry {
                chord: "Enter",
                label: "open result detail (on a result row)",
            },
            Entry {
                chord: "gt / gT (on block)",
                label: "cycle Result / Messages / Plan / Stats",
            },
            Entry {
                chord: "g) / g(  (Alt-) / Alt-()",
                label: "next / prev statement result (multi-statement DB)",
            },
            Entry {
                chord: "Ctrl-C",
                label: "cancel running query",
            },
            Entry {
                chord: "Ctrl-X",
                label: "EXPLAIN current DB block",
            },
            Entry {
                chord: "gr",
                label: "rerun last block (cursor anywhere)",
            },
            Entry {
                chord: "g] / g[",
                label: "jump to next / previous block",
            },
            Entry {
                chord: "gs",
                label: "block settings (alias, connection, method, display…)",
            },
            Entry {
                chord: "gx",
                label: "open export picker (DB result / HTTP request)",
            },
            Entry {
                chord: "gh",
                label: "open block run-history (HTTP blocks)",
            },
            Entry {
                chord: "Ctrl-Shift-C",
                label: "copy HTTP block as cURL",
            },
            Entry {
                chord: "dd / yy (on block)",
                label: "cut / yank entire block",
            },
        ],
    },
    Section {
        title: "Environments & connections",
        entries: &[
            Entry {
                chord: "gV  (Alt-I)",
                label: "variables & environments page (create / edit / secrets)",
            },
            Entry {
                chord: "gC  (Alt-P)",
                label: "connections page (create / edit / test)",
            },
            Entry {
                chord: "gE  (Alt-E)",
                label: "switch active environment",
            },
        ],
    },
    Section {
        title: "Views (DOC / BLOCKS, per pane)",
        entries: &[
            Entry {
                chord: "Alt-M",
                label: "flip the focused pane between DOC and BLOCKS",
            },
            Entry {
                chord: "go  (Alt-O)",
                label: "block under the cursor in the other view, this pane",
            },
            Entry {
                chord: "gO  (Alt-V)",
                label: "same, in a new pane to the right",
            },
        ],
    },
    Section {
        title: "Help & misc",
        entries: &[
            Entry {
                chord: "g?  (Alt-?)",
                label: "this help modal",
            },
            Entry {
                chord: "Alt-,",
                label: "settings (keymaps, theme, vim / standard)",
            },
            Entry {
                chord: "gN",
                label: "insert new block from template",
            },
            Entry {
                chord: ":w / :wq / :q / :q!",
                label: "write / write-quit / quit / force-quit",
            },
            Entry {
                chord: "Ctrl-S",
                label: "save (works in normal + insert)",
            },
            Entry {
                chord: "gW",
                label: "write all dirty tabs",
            },
            Entry {
                chord: ":e <path>",
                label: "open file",
            },
            Entry {
                chord: ":%s/foo/bar",
                label: "substitute (literal, doc-global)",
            },
            Entry {
                chord: ":N",
                label: "go to line N (e.g., :42)",
            },
            Entry {
                chord: "u / Ctrl-R",
                label: "undo / redo",
            },
            Entry {
                chord: "Y (in detail modal)",
                label: "copy entire body to clipboard",
            },
        ],
    },
];

/// Rows that read differently in standard mode, keyed by their chord in
/// `SECTIONS`: standard has no ex line, its `Ctrl-C` quits when nothing
/// is selected, and `Esc` cancels a run instead.
const STANDARD_ROWS: &[(&str, Entry)] = &[
    (
        "Ctrl-C",
        Entry {
            chord: "Esc",
            label: "cancel running query",
        },
    ),
    (
        ":w / :wq / :q / :q!",
        Entry {
            chord: "Ctrl-C",
            label: "quit (copies when text is selected)",
        },
    ),
];

fn row(entry: &'static Entry, mode: EditorMode) -> &'static Entry {
    if mode != EditorMode::Standard {
        return entry;
    }
    STANDARD_ROWS
        .iter()
        .find(|(chord, _)| *chord == entry.chord)
        .map_or(entry, |(_, standard)| standard)
}

pub fn render(frame: &mut Frame, editor_area: Rect, mode: EditorMode) {
    let popup = compute_popup_rect(editor_area);
    let bg_style = Style::default()
        .bg(crate::ui::palette::popup_bg())
        .fg(crate::ui::palette::foreground());

    crate::ui::modal_frame::fill_panel(frame, popup);

    let outer = crate::ui::modal_frame::modal_block(" Keymap help · g? ");
    let inner = outer.inner(popup);
    frame.render_widget(outer, popup);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(inner);
    let body_area = chunks[0];
    let footer_area = chunks[1];

    // Pre-compute the chord-column width so descriptions line up
    // across sections. Add a 2-cell gutter between chord and label.
    let chord_width = SECTIONS
        .iter()
        .flat_map(|s| s.entries.iter())
        .map(|e| row(e, mode).chord.chars().count())
        .max()
        .unwrap_or(8);

    let mut lines: Vec<Line> = Vec::new();
    for (idx, section) in SECTIONS.iter().enumerate() {
        if idx > 0 {
            lines.push(Line::from(""));
        }
        lines.push(Line::from(Span::styled(
            format!("  {}", section.title),
            Style::default()
                .fg(crate::ui::palette::accent())
                .add_modifier(Modifier::BOLD),
        )));
        for entry in section.entries {
            let entry = row(entry, mode);
            let pad = chord_width.saturating_sub(entry.chord.chars().count());
            let chord_cell = format!("    {}{:>pad$}  ", entry.chord, "", pad = pad);
            lines.push(Line::from(vec![
                Span::styled(
                    chord_cell,
                    Style::default()
                        .fg(crate::ui::palette::popup_border_accent())
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    entry.label,
                    Style::default().fg(crate::ui::palette::foreground()),
                ),
            ]));
        }
    }
    frame.render_widget(Paragraph::new(lines).style(bg_style), body_area);

    let footer =
        crate::ui::modal_frame::hint_line_fit(crate::ui::modal_hints::HELP, footer_area.width);
    frame.render_widget(Paragraph::new(footer).style(bg_style), footer_area);
}

/// Compute the popup rect: a roomy ~70×... box, centered horizontally,
/// floated 2 rows below the editor top. Width is 70 (or as much as
/// the editor allows); height fits all sections + chrome but caps at
/// editor_height - 4.
fn compute_popup_rect(area: Rect) -> Rect {
    let lines: usize = SECTIONS.iter().map(|s| s.entries.len() + 2).sum::<usize>() + 1;
    let desired_height = (lines as u16).saturating_add(3);
    let max_height = area.height.saturating_sub(4);
    let height = desired_height.min(max_height).max(10);
    let width = 72u16.min(area.width.saturating_sub(2));
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + 2u16.min(area.height.saturating_sub(height));
    Rect {
        x,
        y,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    fn screen(mode: EditorMode) -> String {
        let mut term = Terminal::new(TestBackend::new(120, 80)).unwrap();
        term.draw(|f| render(f, f.area(), mode)).unwrap();
        let buf = term.backend().buffer().clone();
        (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// What the rows whose chord column is `chord` say (modal border
    /// glyphs and padding stripped).
    fn rows_for(text: &str, chord: &str) -> Vec<String> {
        let frame = |c: char| c.is_whitespace() || !c.is_ascii();
        text.lines()
            .map(|l| l.trim_matches(frame))
            .filter_map(|l| l.strip_prefix(chord))
            .filter(|rest| rest.starts_with("  "))
            .map(|rest| rest.trim().to_string())
            .collect()
    }

    #[test]
    fn standard_help_says_ctrl_c_quits_and_esc_cancels() {
        let text = screen(EditorMode::Standard);
        assert_eq!(
            rows_for(&text, "Ctrl-C"),
            vec!["quit (copies when text is selected)"]
        );
        assert!(!text.contains(":q!"), "no ex line in standard mode");
        assert!(rows_for(&text, "Esc").contains(&"cancel running query".to_string()));
        assert!(text.contains("Ctrl-S"), "untouched rows stay");
    }

    #[test]
    fn help_lists_the_completion_trigger_in_both_profiles() {
        for mode in [EditorMode::Standard, EditorMode::Vim] {
            let text = screen(mode);
            assert_eq!(
                rows_for(&text, "Ctrl-Space"),
                vec!["open completion (insert / standard)"]
            );
        }
    }

    #[test]
    fn vim_help_keeps_the_ex_quit_and_ctrl_c_cancel() {
        let text = screen(EditorMode::Vim);
        assert!(text.contains(":w / :wq / :q / :q!"), "{text}");
        assert_eq!(rows_for(&text, "Ctrl-C"), vec!["cancel running query"]);
    }

    #[test]
    fn help_lists_the_envs_and_connections_pages() {
        let text = screen(EditorMode::Vim);
        for needle in [
            "gV  (Alt-I)",
            "variables & environments page",
            "gC  (Alt-P)",
            "connections page",
            "g) / g(",
            "go  (Alt-O)",
            "gO  (Alt-V)",
        ] {
            assert!(text.contains(needle), "missing {needle:?} in help");
        }
    }
}
