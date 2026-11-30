//! The sidebar's bottom panel: up to three connections and three
//! variables of the active environment, each section headed by the key
//! that opens its page for editing.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::app::{App, SidebarSummary};
use crate::ui::palette;

const MAX_ROWS: usize = 3;
const SECRET_MASK: &str = "••••••";

pub struct SidebarPanel<'a> {
    summary: &'a SidebarSummary,
    has_env: bool,
    connections_key: String,
    variables_key: String,
}

impl<'a> SidebarPanel<'a> {
    pub fn new(
        summary: &'a SidebarSummary,
        has_env: bool,
        connections_key: String,
        variables_key: String,
    ) -> Self {
        Self {
            summary,
            has_env,
            connections_key,
            variables_key,
        }
    }

    pub fn from_app(app: &'a App) -> Self {
        Self::new(
            &app.sidebar_summary,
            app.active_env_name.is_some(),
            crate::ui::blocks_hints::bound_key(app, "open_connections_page"),
            crate::ui::blocks_hints::bound_key(app, "open_envs_page"),
        )
    }

    /// Rows the panel needs: per section a rule, a header and its
    /// items (one placeholder row when empty).
    pub fn height(&self) -> u16 {
        section_height(self.summary.connections.len()) + section_height(self.summary.vars.len())
    }

    pub fn render(&self, frame: &mut Frame, area: Rect) {
        if area.width == 0 || area.height == 0 {
            return;
        }
        let width = area.width as usize;
        let mut lines = Vec::with_capacity(self.height() as usize);

        let conns = &self.summary.connections;
        push_header(
            &mut lines,
            width,
            "CONNECTIONS",
            conns.len(),
            &self.connections_key,
        );
        if conns.is_empty() {
            lines.push(placeholder("no connections"));
        }
        for c in conns.iter().take(MAX_ROWS) {
            lines.push(item(&c.name, &c.driver, width));
        }

        let vars = &self.summary.vars;
        push_header(
            &mut lines,
            width,
            "VARIABLES",
            vars.len(),
            &self.variables_key,
        );
        if vars.is_empty() {
            lines.push(placeholder(if self.has_env {
                "no variables"
            } else {
                "no active environment"
            }));
        }
        for v in vars.iter().take(MAX_ROWS) {
            let value = if v.secret { SECRET_MASK } else { &v.value };
            lines.push(item(&v.key, value, width));
        }

        frame.render_widget(Paragraph::new(lines), area);
    }
}

fn section_height(items: usize) -> u16 {
    2 + items.clamp(1, MAX_ROWS) as u16
}

/// A rule, then ` TITLE n` with the page's key right-aligned.
fn push_header(lines: &mut Vec<Line<'static>>, width: usize, title: &str, n: usize, key: &str) {
    lines.push(Line::from(Span::styled(
        "─".repeat(width),
        Style::default().fg(palette::border()),
    )));
    let mut spans = vec![Span::styled(
        format!(" {title}"),
        Style::default()
            .fg(palette::muted())
            .add_modifier(Modifier::BOLD),
    )];
    if n > 0 {
        spans.push(Span::styled(
            format!(" {n}"),
            Style::default().fg(palette::muted()),
        ));
    }
    let used: usize = spans.iter().map(|s| s.content.chars().count()).sum();
    let key_w = key.chars().count();
    if used + key_w + 2 <= width {
        spans.push(Span::raw(" ".repeat(width - used - key_w - 1)));
        spans.push(Span::styled(
            key.to_string(),
            Style::default().fg(palette::secondary()),
        ));
    }
    lines.push(Line::from(spans));
}

fn placeholder(text: &str) -> Line<'static> {
    Line::from(Span::styled(
        format!(" {text}"),
        Style::default().fg(palette::muted()),
    ))
}

/// ` name      detail ` — the detail (driver, value) right-aligned and
/// muted. A long detail gives way to the name, down to half the row.
fn item(name: &str, detail: &str, width: usize) -> Line<'static> {
    let avail = width.saturating_sub(2);
    let detail_w = detail.chars().count();
    let name_cap = if detail_w == 0 {
        avail
    } else {
        avail.saturating_sub(detail_w.min(avail / 2) + 1)
    };
    let name = truncate(name, name_cap);
    let name_w = name.chars().count();
    let room = avail.saturating_sub(name_w + 1);
    let detail = if room == 0 {
        String::new()
    } else {
        truncate(detail, room)
    };
    let pad = avail.saturating_sub(name_w + detail.chars().count());
    Line::from(vec![
        Span::raw(" "),
        Span::styled(name, Style::default().fg(palette::foreground())),
        Span::raw(" ".repeat(pad)),
        Span::styled(detail, Style::default().fg(palette::muted())),
    ])
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let head: String = s.chars().take(max - 1).collect();
    format!("{head}…")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{SidebarConnection, SidebarVar};
    use ratatui::{backend::TestBackend, buffer::Buffer, Terminal};

    fn conn(name: &str, driver: &str) -> SidebarConnection {
        SidebarConnection {
            name: name.into(),
            driver: driver.into(),
        }
    }

    fn var(key: &str, value: &str, secret: bool) -> SidebarVar {
        SidebarVar {
            key: key.into(),
            value: value.into(),
            secret,
        }
    }

    fn panel(summary: &SidebarSummary, has_env: bool) -> SidebarPanel<'_> {
        SidebarPanel::new(summary, has_env, "Alt-P".into(), "Alt-I".into())
    }

    fn draw(p: &SidebarPanel<'_>, width: u16) -> Buffer {
        let mut t = Terminal::new(TestBackend::new(width, p.height())).unwrap();
        t.draw(|f| p.render(f, f.area())).unwrap();
        t.backend().buffer().clone()
    }

    fn row(buf: &Buffer, y: u16) -> String {
        (0..buf.area.width)
            .map(|x| buf[(x, y)].symbol().to_string())
            .collect()
    }

    #[test]
    fn lists_at_most_three_of_each_with_the_total_and_the_page_key() {
        let summary = SidebarSummary {
            connections: vec![
                conn("prod", "postgres"),
                conn("local", "sqlite"),
                conn("cache", "mysql"),
                conn("extra", "mysql"),
            ],
            vars: vec![
                var("BASE", "http://x", false),
                var("TOKEN", "", true),
                var("A", "1", false),
                var("B", "2", false),
                var("C", "3", false),
            ],
        };
        let p = panel(&summary, true);
        assert_eq!(p.height(), 10);
        let buf = draw(&p, 29);
        assert!(row(&buf, 0).starts_with("───"));
        assert_eq!(
            row(&buf, 1),
            format!(" CONNECTIONS 4{}Alt-P ", " ".repeat(9))
        );
        assert_eq!(row(&buf, 2), format!(" prod{}postgres ", " ".repeat(15)));
        assert_eq!(row(&buf, 4), format!(" cache{}mysql ", " ".repeat(17)));
        assert_eq!(
            row(&buf, 6),
            format!(" VARIABLES 5{}Alt-I ", " ".repeat(11))
        );
        assert_eq!(row(&buf, 7), format!(" BASE{}http://x ", " ".repeat(15)));
        assert_eq!(row(&buf, 8), format!(" TOKEN{}•••••• ", " ".repeat(16)));
        assert_eq!(row(&buf, 9), format!(" A{}1 ", " ".repeat(25)));
        assert_eq!(buf[(1, 1)].fg, palette::muted());
        assert_eq!(buf[(23, 1)].fg, palette::secondary());
        assert_eq!(buf[(1, 2)].fg, palette::foreground());
        assert_eq!(buf[(20, 2)].fg, palette::muted());
    }

    #[test]
    fn empty_sections_keep_their_header_and_say_why() {
        let summary = SidebarSummary::default();
        let p = panel(&summary, false);
        assert_eq!(p.height(), 6);
        let buf = draw(&p, 29);
        assert_eq!(
            row(&buf, 1),
            format!(" CONNECTIONS{}Alt-P ", " ".repeat(11))
        );
        assert_eq!(row(&buf, 2).trim_end(), " no connections");
        assert_eq!(row(&buf, 5).trim_end(), " no active environment");
        let p = panel(&summary, true);
        assert_eq!(row(&draw(&p, 29), 5).trim_end(), " no variables");
    }

    #[test]
    fn long_values_are_cut_before_the_name() {
        let summary = SidebarSummary {
            connections: Vec::new(),
            vars: vec![var("BASE_URL", "http://localhost:8080/api/v1", false)],
        };
        let buf = draw(&panel(&summary, true), 29);
        assert_eq!(row(&buf, 5), " BASE_URL http://localhost:… ");
    }

    #[test]
    fn a_narrow_sidebar_drops_the_key_and_squeezes_rows() {
        let summary = SidebarSummary {
            connections: vec![conn("a-very-long-connection-name", "postgres")],
            vars: Vec::new(),
        };
        let buf = draw(&panel(&summary, true), 12);
        assert_eq!(row(&buf, 1), " CONNECTIONS");
        assert_eq!(row(&buf, 2), " a-v… post… ");
    }

    #[test]
    fn truncate_handles_the_edges() {
        assert_eq!(truncate("abc", 3), "abc");
        assert_eq!(truncate("abcd", 3), "ab…");
        assert_eq!(truncate("abcd", 0), "");
    }
}
