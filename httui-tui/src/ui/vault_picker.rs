//! Compact popup that lists registered vaults so the user can swap
//! workspace without restarting the binary. Triggered by `Alt+W`
//! (configurable); navigated with `j`/`k` or arrows; `Enter`
//! activates, `Esc`/`Ctrl-C` close.
//!
//! Visual: a wider variant of `environment_picker` because vault
//! paths are longer than env names. Same border / footer chrome so
//! the picker family looks consistent.

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
    Frame,
};

use crate::app::VaultPickerState;

const MAX_VISIBLE_ROWS: usize = 12;

/// `/Users/joao/foo` → `~/foo` when `$HOME` matches. Leaves anything
/// else untouched. Cosmetic only — the picker still operates on the
/// canonical absolute path stored in `state.entries`.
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

pub fn render(frame: &mut Frame, editor_area: Rect, state: &VaultPickerState) {
    let popup = compute_popup_rect(frame.area(), editor_area, state);
    let bg_style = Style::default()
        .bg(crate::ui::palette::popup_bg())
        .fg(crate::ui::palette::foreground());

    crate::ui::modal_frame::fill_panel(frame, popup);

    let title = format!(
        " Pick vault · {}/{} ",
        state.selected + 1,
        state.entries.len()
    );
    let outer = crate::ui::modal_frame::modal_block(title);
    let inner = outer.inner(popup);
    frame.render_widget(outer, popup);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),    // list
            Constraint::Length(1), // verbs footer (n/c/o/s)
            Constraint::Length(1), // nav footer (jk/Enter/Esc)
        ])
        .split(inner);
    let body_area = chunks[0];
    let verbs_area = chunks[1];
    let nav_area = chunks[2];

    let items: Vec<ListItem> = state
        .entries
        .iter()
        .map(|path| {
            let is_active = state.active.as_deref() == Some(path.as_str());
            let marker = if is_active { "● " } else { "  " };
            ListItem::new(Line::from(vec![
                Span::styled(
                    marker,
                    Style::default()
                        .bg(crate::ui::palette::popup_bg())
                        .fg(Color::LightMagenta),
                ),
                Span::styled(
                    collapse_home(path),
                    Style::default()
                        .bg(crate::ui::palette::popup_bg())
                        .fg(crate::ui::palette::foreground()),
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

    frame.render_widget(
        Paragraph::new(crate::ui::modal_frame::hint_line_fit(
            crate::ui::modal_hints::VAULT_PICKER_VERBS,
            verbs_area.width,
        ))
        .style(bg_style),
        verbs_area,
    );
    frame.render_widget(
        Paragraph::new(crate::ui::modal_frame::hint_line_fit(
            crate::ui::modal_hints::VAULT_PICKER,
            nav_area.width,
        ))
        .style(bg_style),
        nav_area,
    );
}

/// Width fits the longest path and both footers (at least 50, at most
/// the screen). Height is `min(entries, MAX_VISIBLE_ROWS) + chrome`.
/// Centered over `area`, dropped 3 rows below the top.
fn compute_popup_rect(screen: Rect, area: Rect, state: &VaultPickerState) -> Rect {
    const PADDING: u16 = 6;
    let longest = state
        .entries
        .iter()
        .map(|p| collapse_home(p).chars().count())
        .max()
        .unwrap_or(30) as u16;
    // The nav footer is the wider of the two.
    let width = crate::ui::modal_frame::popup_width(
        longest.saturating_add(PADDING).max(50),
        crate::ui::modal_hints::VAULT_PICKER,
        screen,
    );
    let visible = state.entries.len().min(MAX_VISIBLE_ROWS) as u16;
    // list rows + verbs footer + nav footer + 2 borders.
    let height = visible + 4;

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

    #[test]
    fn collapse_home_swaps_only_leading_match() {
        std::env::set_var("HOME", "/Users/test");
        assert_eq!(collapse_home("/Users/test/notes"), "~/notes");
        // Different leading path stays as-is.
        assert_eq!(collapse_home("/opt/data"), "/opt/data");
        // Substring match in the middle isn't collapsed.
        assert_eq!(
            collapse_home("/var/log/Users/test/x"),
            "/var/log/Users/test/x"
        );
    }

    #[test]
    fn collapse_home_passes_through_when_home_empty() {
        std::env::set_var("HOME", "");
        assert_eq!(collapse_home("/whatever/path"), "/whatever/path");
    }

    #[test]
    fn compute_popup_rect_fits_long_paths_within_area() {
        let state = VaultPickerState {
            entries: vec!["/very/long/path/to/vault".into()],
            selected: 0,
            active: None,
        };
        let area = Rect {
            x: 0,
            y: 0,
            width: 100,
            height: 30,
        };
        let popup = compute_popup_rect(area, area, &state);
        assert!(popup.width <= area.width.saturating_sub(2));
        assert!(popup.width >= 50, "minimum clamp must hold");
    }

    fn render_with(state: &VaultPickerState) {
        let backend = ratatui::backend::TestBackend::new(80, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|f| {
                render(
                    f,
                    Rect {
                        x: 0,
                        y: 0,
                        width: 80,
                        height: 24,
                    },
                    state,
                );
            })
            .unwrap();
    }

    #[test]
    fn render_smoke_empty_state() {
        let state = VaultPickerState {
            entries: vec![],
            selected: 0,
            active: None,
        };
        render_with(&state);
    }

    #[test]
    fn render_smoke_with_entries_and_selection() {
        let state = VaultPickerState {
            entries: vec![
                "/home/u/vault-a".into(),
                "/home/u/vault-b".into(),
                "/home/u/vault-c".into(),
            ],
            selected: 1,
            active: Some("/home/u/vault-b".into()),
        };
        render_with(&state);
    }

    #[test]
    fn render_smoke_long_list_overflow() {
        let entries: Vec<String> = (0..40).map(|i| format!("/v/path-{i}")).collect();
        let state = VaultPickerState {
            entries,
            selected: 25,
            active: None,
        };
        render_with(&state);
    }

    #[test]
    fn a_narrow_screen_drops_trailing_hints_whole() {
        let state = VaultPickerState {
            entries: vec!["/v/a".into()],
            selected: 0,
            active: None,
        };
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(30, 12)).unwrap();
        terminal.draw(|f| render(f, f.area(), &state)).unwrap();
        let buf = terminal.backend().buffer().clone();
        let rows: Vec<String> = (0..12)
            .map(|y| (0..30).map(|x| buf[(x, y)].symbol()).collect())
            .collect();
        let nav = rows.iter().find(|r| r.contains("j/k move")).unwrap();
        assert!(nav.contains("Enter switch"), "{nav}");
        assert!(!nav.contains("Esc"), "partial hint dropped: {nav}");
        let verbs = rows.iter().find(|r| r.contains("n new")).unwrap();
        assert!(verbs.contains("o open"), "verbs fit: {verbs}");
    }

    #[test]
    fn collapse_home_replaces_user_dir_with_tilde() {
        let home = std::env::var("HOME").unwrap_or_default();
        if home.is_empty() {
            return;
        }
        let p = format!("{home}/foo/bar");
        let s = collapse_home(&p);
        assert!(s.starts_with("~/"), "got: {s}");
    }

    #[test]
    fn collapse_home_preserves_non_home_paths() {
        let s = collapse_home("/etc/foo");
        assert_eq!(s, "/etc/foo");
    }
}
