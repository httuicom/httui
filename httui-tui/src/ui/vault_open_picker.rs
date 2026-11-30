//! directory navigator. Lists the current directory's
//! children with `..` always on top; vault roots are marked so the
//! user knows which entries activate vs which just descend.

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
    Frame,
};

use crate::app::{VaultOpenEntryKind, VaultOpenPickerState};

const MAX_VISIBLE_ROWS: usize = 16;

fn collapse_home(path: &str) -> String {
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            if let Some(rest) = path.strip_prefix(&home) {
                return format!("~{rest}");
            }
        }
    }
    path.to_string()
}

/// `path` cut to its last `max` columns, the dropped head marked `…`:
/// the deepest directories are the ones that tell where the user is.
fn path_tail(path: &str, max: usize) -> String {
    let count = path.chars().count();
    if count <= max {
        return path.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let keep = max - 1;
    let tail: String = path.chars().skip(count - keep).collect();
    format!("…{tail}")
}

/// The title naming the directory being listed, eliding the path's
/// head so it fits a popup `width` columns wide.
fn title_for(cwd: &str, width: u16) -> String {
    const PREFIX: &str = " Open vault · ";
    // Borders on both sides, the prefix, and the trailing space.
    let room = usize::from(width.saturating_sub(2)).saturating_sub(PREFIX.chars().count() + 1);
    format!("{PREFIX}{} ", path_tail(cwd, room))
}

pub fn render(frame: &mut Frame, editor_area: Rect, state: &VaultOpenPickerState) {
    let popup = compute_popup_rect(frame.area(), editor_area, state);
    let bg_style = Style::default()
        .bg(crate::ui::palette::popup_bg())
        .fg(crate::ui::palette::foreground());

    crate::ui::modal_frame::fill_panel(frame, popup);

    let cwd_display = collapse_home(&state.cwd.display().to_string());
    let title = title_for(&cwd_display, popup.width);
    let outer = crate::ui::modal_frame::modal_block(title);
    let inner = outer.inner(popup);
    frame.render_widget(outer, popup);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(inner);
    let body_area = chunks[0];
    let footer_area = chunks[1];

    let items: Vec<ListItem> = state
        .entries
        .iter()
        .map(|e| {
            let (marker, marker_style, suffix) = match e.kind {
                VaultOpenEntryKind::Parent => (
                    "↑ ",
                    Style::default()
                        .bg(crate::ui::palette::popup_bg())
                        .fg(crate::ui::palette::muted()),
                    "",
                ),
                VaultOpenEntryKind::Directory => (
                    "/ ",
                    Style::default()
                        .bg(crate::ui::palette::popup_bg())
                        .fg(Color::Gray),
                    "/",
                ),
                VaultOpenEntryKind::Vault => (
                    "● ",
                    Style::default()
                        .bg(crate::ui::palette::popup_bg())
                        .fg(Color::LightMagenta),
                    "  [vault]",
                ),
            };
            ListItem::new(Line::from(vec![
                Span::styled(marker, marker_style),
                Span::styled(
                    e.name.clone(),
                    Style::default()
                        .bg(crate::ui::palette::popup_bg())
                        .fg(crate::ui::palette::foreground()),
                ),
                Span::styled(
                    suffix.to_string(),
                    Style::default()
                        .bg(crate::ui::palette::popup_bg())
                        .fg(crate::ui::palette::muted()),
                ),
            ]))
        })
        .collect();
    let list = List::new(items)
        .style(bg_style)
        .highlight_style(crate::ui::modal_frame::selected_row());
    let mut list_state = ListState::default();
    list_state.select(Some(
        state.selected.min(state.entries.len().saturating_sub(1)),
    ));
    frame.render_stateful_widget(list, body_area, &mut list_state);

    let footer = crate::ui::modal_frame::hint_line_fit(
        crate::ui::modal_hints::VAULT_OPEN,
        footer_area.width,
    );
    frame.render_widget(Paragraph::new(footer).style(bg_style), footer_area);
}

/// Wide enough for the longest entry and the footer (at least 50, at
/// most the screen), centered over `area`.
fn compute_popup_rect(screen: Rect, area: Rect, state: &VaultOpenPickerState) -> Rect {
    const PADDING: u16 = 10;
    let longest = state
        .entries
        .iter()
        .map(|e| e.name.chars().count())
        .max()
        .unwrap_or(30) as u16;
    let width = crate::ui::modal_frame::popup_width(
        longest.saturating_add(PADDING).max(50),
        crate::ui::modal_hints::VAULT_OPEN,
        screen,
    );
    let visible = state.entries.len().min(MAX_VISIBLE_ROWS) as u16;
    let height = visible.max(1) + 3;

    let x = crate::ui::modal_frame::centered_x(area, screen, width);
    let y = area.y + 3u16.min(area.height.saturating_sub(height));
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
    use crate::app::{VaultOpenEntry, VaultOpenEntryKind};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn dump(terminal: &Terminal<TestBackend>) -> String {
        let buf = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                if let Some(cell) = buf.cell((x, y)) {
                    out.push_str(cell.symbol());
                }
            }
            out.push('\n');
        }
        out
    }

    fn state(entries: &[(&str, VaultOpenEntryKind)]) -> VaultOpenPickerState {
        VaultOpenPickerState {
            cwd: std::path::PathBuf::from("/tmp"),
            entries: entries
                .iter()
                .map(|(n, k)| VaultOpenEntry {
                    name: (*n).to_string(),
                    kind: *k,
                })
                .collect(),
            selected: 0,
        }
    }

    #[test]
    fn collapse_home_strips_home_prefix() {
        std::env::set_var("HOME", "/Users/test");
        assert_eq!(collapse_home("/Users/test/projects"), "~/projects");
    }

    #[test]
    fn compute_popup_rect_fits_within_area() {
        let s = state(&[
            ("..", VaultOpenEntryKind::Parent),
            ("project-a", VaultOpenEntryKind::Vault),
        ]);
        let area = Rect {
            x: 0,
            y: 0,
            width: 100,
            height: 30,
        };
        let popup = compute_popup_rect(area, area, &s);
        assert!(popup.width <= area.width.saturating_sub(2));
        assert!(popup.width >= 50, "minimum clamp must hold");
    }

    fn rows(terminal: &Terminal<TestBackend>) -> Vec<String> {
        dump(terminal).lines().map(str::to_string).collect()
    }

    #[test]
    fn beside_the_sidebar_at_80_cols_the_whole_footer_shows_on_screen() {
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        let s = state(&[("..", VaultOpenEntryKind::Parent)]);
        terminal
            .draw(|f| render(f, Rect::new(30, 1, 50, 22), &s))
            .unwrap();
        let rows = rows(&terminal);
        let footer = rows.iter().find(|r| r.contains("j/k move")).unwrap();
        assert!(footer.contains("Bksp up  Esc/q close"), "{footer}");
        let top = rows.iter().find(|r| r.contains('╭')).unwrap();
        assert_eq!(top.find('╭'), Some(15), "spills over the sidebar: {top}");
        assert!(top.ends_with('╮'), "inside the screen: {top}");
    }

    #[test]
    fn a_narrow_screen_drops_trailing_hints_whole() {
        let mut terminal = Terminal::new(TestBackend::new(40, 20)).unwrap();
        let s = state(&[("..", VaultOpenEntryKind::Parent)]);
        terminal.draw(|f| render(f, f.area(), &s)).unwrap();
        let rows = rows(&terminal);
        let footer = rows.iter().find(|r| r.contains("j/k move")).unwrap();
        assert!(footer.contains("Enter descend"), "{footer}");
        assert!(
            !footer.contains("open as"),
            "partial hint dropped: {footer}"
        );
    }

    #[test]
    fn a_long_path_title_keeps_its_tail() {
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        let mut s = state(&[("..", VaultOpenEntryKind::Parent)]);
        s.cwd = std::path::PathBuf::from(
            "/private/tmp/agent-runs/a-rather-long-session-directory-name/scratch/smoke-vault",
        );
        terminal
            .draw(|f| render(f, Rect::new(30, 1, 50, 22), &s))
            .unwrap();
        let top = rows(&terminal)
            .into_iter()
            .find(|r| r.contains("Open vault"))
            .unwrap();
        assert!(top.contains("· …"), "head elided: {top}");
        assert!(top.contains("scratch/smoke-vault ╮"), "tail kept: {top}");
        assert!(!top.contains("/private"), "{top}");
    }

    #[test]
    fn path_tail_elides_only_what_does_not_fit() {
        assert_eq!(path_tail("~/notes", 20), "~/notes");
        assert_eq!(path_tail("/a/b/c/d", 5), "…/c/d");
        assert_eq!(path_tail("/a/b", 1), "…");
        assert_eq!(path_tail("/a/b", 0), "");
        assert_eq!(title_for("~/notes", 60), " Open vault · ~/notes ");
    }

    #[test]
    fn render_paints_title_entries_and_footer() {
        let backend = TestBackend::new(100, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        let s = state(&[
            ("..", VaultOpenEntryKind::Parent),
            ("docs", VaultOpenEntryKind::Directory),
            ("notes-vault", VaultOpenEntryKind::Vault),
        ]);
        terminal
            .draw(|f| {
                render(f, f.area(), &s);
            })
            .unwrap();
        let painted = dump(&terminal);
        assert!(painted.contains("Open vault"));
        assert!(painted.contains("docs"));
        assert!(painted.contains("notes-vault"));
        assert!(painted.contains("vault"), "marker suffix present");
        assert!(painted.contains("j/k move"));
    }

    #[test]
    fn render_handles_empty_entries_list() {
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        let s = state(&[]);
        terminal
            .draw(|f| {
                render(f, f.area(), &s);
            })
            .unwrap();
        let painted = dump(&terminal);
        assert!(painted.contains("Open vault"));
    }
}
