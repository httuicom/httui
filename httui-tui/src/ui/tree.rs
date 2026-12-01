//! File-tree sidebar renderer. A right divider separates it from the
//! editor panes; rows show files/dirs and (in BLOCKS mode) the
//! executable blocks under each file. The divider + the selected row
//! brighten to the accent when the sidebar holds keyboard focus.

use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
    Frame,
};

use std::collections::HashSet;

use crate::tree::FileTree;

const SIDEBAR_WIDTH: u16 = 30;
const MIN_TREE_ROWS: u16 = 5;

pub fn width() -> u16 {
    SIDEBAR_WIDTH
}

/// `dirty_files` holds vault-relative paths of files that have at least
/// one block in draft (committed-but-unsaved in some pane). Matching
/// file rows get a `●` dot. Empty outside BLOCKS view. Returns the
/// selected row's screen rect (sidebar width), so a popup opened from
/// the sidebar can sit beside it. `jump_key` is the quick-open key the
/// top line advertises; the line stays empty when it is unbound.
#[allow(clippy::too_many_arguments)] // one per input the sidebar paints
pub fn render(
    frame: &mut Frame,
    area: Rect,
    tree: &FileTree,
    focused: bool,
    dirty_files: &HashSet<String>,
    run_dots: &std::collections::HashMap<(usize, usize), crate::app::RunDot>,
    panel: Option<&crate::ui::sidebar_panel::SidebarPanel<'_>>,
    jump_key: &str,
) -> Option<Rect> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    // No box — a single right divider separates the sidebar from the
    // panes; it brightens to the accent when the sidebar holds focus.
    let divider_color = if focused {
        crate::ui::palette::accent()
    } else {
        crate::ui::palette::border()
    };
    let block = Block::default()
        .borders(Borders::RIGHT)
        .border_style(Style::default().fg(divider_color));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    // Top line: the quick-jump hint; the tree list fills the rest.
    let rows = ratatui::layout::Layout::default()
        .direction(ratatui::layout::Direction::Vertical)
        .constraints([
            ratatui::layout::Constraint::Length(1),
            ratatui::layout::Constraint::Min(0),
        ])
        .split(inner);
    let jump = if jump_key.is_empty() {
        Line::default()
    } else {
        Line::from(vec![
            Span::styled(
                format!(" {jump_key}"),
                Style::default().fg(crate::ui::palette::accent()),
            ),
            Span::styled("  Jump…", Style::default().fg(crate::ui::palette::muted())),
        ])
    };
    frame.render_widget(Paragraph::new(jump), rows[0]);
    let list_area = match panel {
        // The panel only shows while the tree keeps a few rows of its own.
        Some(p) if rows[1].height >= p.height() + MIN_TREE_ROWS => {
            let parts = ratatui::layout::Layout::default()
                .direction(ratatui::layout::Direction::Vertical)
                .constraints([
                    ratatui::layout::Constraint::Min(0),
                    ratatui::layout::Constraint::Length(p.height()),
                ])
                .split(rows[1]);
            p.render(frame, parts[1]);
            parts[0]
        }
        _ => rows[1],
    };

    let block_mode = tree.block_index.is_some();
    let items: Vec<ListItem> = tree
        .entries
        .iter()
        .map(|node| {
            let indent = "  ".repeat(node.depth);
            if let Some(meta) = node.block.as_ref() {
                // Block row: last-run dot, the kind (HTTP method in its
                // color, or `SQL`) and the bold alias.
                let dot = run_dots
                    .get(&(meta.file_idx, meta.block_idx))
                    .map_or(Span::raw("  "), |d| {
                        Span::styled("● ", Style::default().fg(run_dot_color(*d)))
                    });
                let (kind, kind_color) = block_kind(meta);
                return ListItem::new(Line::from(vec![
                    Span::raw(indent),
                    dot,
                    Span::styled(format!("{kind:<6}"), Style::default().fg(kind_color)),
                    Span::raw(" "),
                    Span::styled(
                        meta.label.clone(),
                        Style::default().add_modifier(Modifier::BOLD),
                    ),
                ]));
            }
            let expandable = node.is_dir || block_mode;
            let icon = if expandable {
                if tree.expanded.contains(&node.path) {
                    "▾ "
                } else {
                    "▸ "
                }
            } else {
                "  "
            };
            let name_style = if node.is_dir {
                Style::default().fg(Color::LightCyan)
            } else {
                Style::default()
            };
            let mut spans = vec![
                Span::raw(indent),
                Span::styled(icon, Style::default().fg(crate::ui::palette::muted())),
                Span::styled(node.name.clone(), name_style),
            ];
            if !node.is_dir && dirty_files.contains(&node.path) {
                spans.push(Span::raw(" "));
                spans.push(Span::styled(
                    "●",
                    Style::default().fg(crate::ui::palette::amber()),
                ));
            }
            ListItem::new(Line::from(spans))
        })
        .collect();

    let highlight_style = if focused {
        crate::ui::modal_frame::selected_row()
    } else {
        crate::ui::modal_frame::selected_row_unfocused()
    };

    let list = List::new(items)
        .highlight_style(highlight_style)
        .highlight_symbol("");
    let mut state = ListState::default();
    if !tree.entries.is_empty() {
        state.select(Some(tree.selected.min(tree.entries.len() - 1)));
    }
    frame.render_stateful_widget(list, list_area, &mut state);
    let row = state.selected()?.checked_sub(state.offset())? as u16;
    (row < list_area.height).then(|| Rect {
        x: area.x,
        y: list_area.y + row,
        width: area.width,
        height: 1,
    })
}

/// The block's kind as shown everywhere in BLOCKS view: its HTTP method
/// in the method color, `SQL` for DB blocks.
pub fn block_kind(meta: &crate::tree::TreeBlockMeta) -> (String, ratatui::style::Color) {
    kind_label(&meta.block_type, meta.method.as_deref())
}

/// Shared by the sidebar, the BLOCKS tab bar and the block header.
pub fn kind_label(block_type: &str, method: Option<&str>) -> (String, ratatui::style::Color) {
    if block_type == "http" {
        let method = method.unwrap_or("GET");
        (
            method.to_string(),
            crate::ui::blocks::http_panel::method_color(method),
        )
    } else if block_type.starts_with("db") {
        ("SQL".into(), crate::ui::palette::popup_border_accent())
    } else if block_type == "shell" {
        (
            crate::ui::blocks::shell_panel::KIND_LABEL.into(),
            crate::ui::blocks::shell_panel::kind_color(),
        )
    } else {
        (block_type.to_string(), crate::ui::palette::muted())
    }
}

fn run_dot_color(dot: crate::app::RunDot) -> ratatui::style::Color {
    match dot {
        crate::app::RunDot::Ok => crate::ui::palette::success(),
        crate::app::RunDot::Warn => crate::ui::palette::amber(),
        crate::app::RunDot::Fail => crate::ui::palette::error(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::{FileTree, TreeBlockMeta, TreeNode};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn term(w: u16, h: u16) -> Terminal<TestBackend> {
        Terminal::new(TestBackend::new(w, h)).unwrap()
    }

    fn buffer_text(t: &Terminal<TestBackend>) -> String {
        let buf = t.backend().buffer();
        let mut out = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                out.push_str(buf.cell((x, y)).unwrap().symbol());
            }
            out.push('\n');
        }
        out
    }

    fn fixture() -> FileTree {
        let mut tree = FileTree {
            entries: vec![
                TreeNode {
                    name: "notes".into(),
                    path: "notes".into(),
                    is_dir: true,
                    depth: 0,
                    block: None,
                },
                TreeNode {
                    name: "alpha.md".into(),
                    path: "notes/alpha.md".into(),
                    is_dir: false,
                    depth: 1,
                    block: None,
                },
                TreeNode {
                    name: "beta.md".into(),
                    path: "notes/beta.md".into(),
                    is_dir: false,
                    depth: 1,
                    block: None,
                },
            ],
            ..FileTree::default()
        };
        tree.expanded.insert("notes".into());
        tree
    }

    #[test]
    fn width_is_a_stable_constant() {
        assert_eq!(width(), 30);
    }

    #[test]
    fn renders_files_and_dir_icon() {
        let mut t = term(30, 8);
        let tree = fixture();
        t.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 30, 8),
                &tree,
                false,
                &HashSet::new(),
                &Default::default(),
                None,
                "Ctrl-P",
            );
        })
        .unwrap();
        let text = buffer_text(&t);
        assert!(text.contains("notes"));
        assert!(text.contains("alpha.md"));
        assert!(text.contains("beta.md"));
        // Expanded folder shows the down-pointing triangle.
        assert!(text.contains("▾"));
    }

    #[test]
    fn shows_jump_hint() {
        let mut t = term(30, 8);
        let tree = fixture();
        t.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 30, 8),
                &tree,
                false,
                &HashSet::new(),
                &Default::default(),
                None,
                "Alt-J",
            );
        })
        .unwrap();
        assert!(buffer_text(&t).contains("Alt-J  Jump"));
    }

    #[test]
    fn unbound_quick_open_leaves_the_jump_line_empty() {
        let mut t = term(30, 8);
        let tree = fixture();
        t.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 30, 8),
                &tree,
                false,
                &HashSet::new(),
                &Default::default(),
                None,
                "",
            );
        })
        .unwrap();
        let text = buffer_text(&t);
        assert!(!text.contains("Jump"));
        assert!(text.contains("alpha.md"));
    }

    #[test]
    fn collapsed_dir_uses_right_pointing_icon() {
        let mut t = term(30, 8);
        let mut tree = fixture();
        tree.expanded.clear();
        t.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 30, 8),
                &tree,
                false,
                &HashSet::new(),
                &Default::default(),
                None,
                "Ctrl-P",
            );
        })
        .unwrap();
        assert!(buffer_text(&t).contains("▸"), "collapsed icon missing");
    }

    #[test]
    fn empty_tree_renders_without_panic() {
        let mut t = term(30, 6);
        let tree = FileTree::default();
        t.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 30, 6),
                &tree,
                false,
                &HashSet::new(),
                &Default::default(),
                None,
                "Ctrl-P",
            );
        })
        .unwrap();
        assert!(buffer_text(&t).contains("Jump"));
    }

    #[test]
    fn focused_and_unfocused_both_render() {
        // Smoke test for both branches of the focus styling.
        let tree = fixture();
        for focused in [false, true] {
            let mut t = term(30, 8);
            t.draw(|f| {
                render(
                    f,
                    Rect::new(0, 0, 30, 8),
                    &tree,
                    focused,
                    &HashSet::new(),
                    &Default::default(),
                    None,
                    "Ctrl-P",
                );
            })
            .unwrap();
            assert!(buffer_text(&t).contains("alpha.md"));
        }
    }

    #[test]
    fn selected_index_is_clamped_to_last_entry() {
        // Defensive: an out-of-range selection must not panic.
        let mut t = term(30, 8);
        let mut tree = fixture();
        tree.selected = 999;
        t.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 30, 8),
                &tree,
                true,
                &HashSet::new(),
                &Default::default(),
                None,
                "Ctrl-P",
            );
        })
        .unwrap();
        assert!(buffer_text(&t).contains("beta.md"));
    }

    fn block_row(block_type: &str, label: &str) -> FileTree {
        FileTree {
            entries: vec![
                TreeNode {
                    name: "api.md".into(),
                    path: "api.md".into(),
                    is_dir: false,
                    depth: 0,
                    block: None,
                },
                TreeNode {
                    name: label.into(),
                    path: "api.md".into(),
                    is_dir: false,
                    depth: 1,
                    block: Some(TreeBlockMeta {
                        file_idx: 0,
                        block_idx: 0,
                        block_type: block_type.into(),
                        label: label.into(),
                        method: None,
                    }),
                },
            ],
            ..FileTree::default()
        }
    }

    #[test]
    fn block_row_shows_the_http_method_and_alias() {
        let mut t = term(30, 8);
        let tree = block_row("http", "login");
        t.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 30, 8),
                &tree,
                false,
                &HashSet::new(),
                &Default::default(),
                None,
                "Ctrl-P",
            );
        })
        .unwrap();
        let text = buffer_text(&t);
        assert!(text.contains("GET    login"), "method + alias: {text}");
    }

    #[test]
    fn db_block_row_reads_sql() {
        let mut t = term(30, 8);
        let tree = block_row("db-postgres", "audit");
        t.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 30, 8),
                &tree,
                false,
                &HashSet::new(),
                &Default::default(),
                None,
                "Ctrl-P",
            );
        })
        .unwrap();
        let text = buffer_text(&t);
        assert!(text.contains("SQL    audit"), "SQL kind: {text}");
    }

    #[test]
    fn a_block_row_carries_its_last_run_dot() {
        let mut t = term(30, 8);
        let tree = block_row("http", "login");
        let mut dots = std::collections::HashMap::new();
        dots.insert((0, 0), crate::app::RunDot::Fail);
        t.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 30, 8),
                &tree,
                false,
                &HashSet::new(),
                &dots,
                None,
                "Ctrl-P",
            );
        })
        .unwrap();
        let buf = t.backend().buffer().clone();
        let (x, y) = (0..8u16)
            .flat_map(|y| (0..30u16).map(move |x| (x, y)))
            .find(|&(x, y)| buf[(x, y)].symbol() == "●")
            .expect("a dot");
        assert_eq!(buf[(x, y)].fg, crate::ui::palette::error());
    }

    fn draw_with_panel(height: u16) -> String {
        let summary = crate::app::SidebarSummary::default();
        let panel = crate::ui::sidebar_panel::SidebarPanel::new(
            &summary,
            false,
            "Alt-P".into(),
            "Alt-I".into(),
        );
        let mut t = term(30, height);
        let tree = fixture();
        t.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 30, height),
                &tree,
                false,
                &HashSet::new(),
                &Default::default(),
                Some(&panel),
                "Ctrl-P",
            );
        })
        .unwrap();
        buffer_text(&t)
    }

    #[test]
    fn the_panel_sits_under_the_tree_when_there_is_room() {
        let text = draw_with_panel(14);
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[1].contains("notes"), "tree keeps the top");
        assert!(lines[8].starts_with("───"), "{text}");
        assert!(lines[9].contains("CONNECTIONS"), "{text}");
        assert!(lines[13].contains("no active environment"), "{text}");
    }

    #[test]
    fn render_reports_the_selected_rows_rect() {
        let mut t = term(30, 8);
        let mut tree = fixture();
        tree.selected = 2;
        let mut row = None;
        t.draw(|f| {
            row = render(
                f,
                Rect::new(0, 0, 30, 8),
                &tree,
                true,
                &HashSet::new(),
                &Default::default(),
                None,
                "Ctrl-P",
            )
        })
        .unwrap();
        assert_eq!(row, Some(Rect::new(0, 3, 30, 1)), "jump hint is row 0");
        let mut none = Some(Rect::default());
        t.draw(|f| {
            none = render(
                f,
                Rect::new(0, 0, 0, 0),
                &tree,
                true,
                &HashSet::new(),
                &Default::default(),
                None,
                "Ctrl-P",
            )
        })
        .unwrap();
        assert_eq!(none, None);
    }

    #[test]
    fn a_short_sidebar_hides_the_panel() {
        assert!(!draw_with_panel(10).contains("CONNECTIONS"));
    }

    #[test]
    fn kind_labels_name_http_by_method_and_db_as_sql() {
        assert_eq!(kind_label("http", Some("DELETE")).0, "DELETE");
        assert_eq!(kind_label("db-sqlite", None).0, "SQL");
        assert_eq!(kind_label("e2e", None).0, "e2e");
    }

    #[test]
    fn dirty_file_gets_dot() {
        let mut t = term(30, 8);
        let tree = fixture();
        let mut dirty = HashSet::new();
        dirty.insert("notes/alpha.md".to_string());
        t.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 30, 8),
                &tree,
                false,
                &dirty,
                &Default::default(),
                None,
                "Ctrl-P",
            );
        })
        .unwrap();
        assert!(buffer_text(&t).contains("●"), "dirty dot missing");
    }

    #[test]
    fn clean_files_have_no_dot() {
        let mut t = term(30, 8);
        let tree = fixture();
        t.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 30, 8),
                &tree,
                false,
                &HashSet::new(),
                &Default::default(),
                None,
                "Ctrl-P",
            );
        })
        .unwrap();
        assert!(!buffer_text(&t).contains("●"), "unexpected dirty dot");
    }
}
