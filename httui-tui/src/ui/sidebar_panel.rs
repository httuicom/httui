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
            lines.push(connection_row(&c.name, &c.driver, width));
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
            lines.push(var_row(&v.key, value, width));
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
            .fg(palette::secondary())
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
            Style::default().fg(palette::accent()),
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

/// ` name      PROD PG ` — the driver as a colored code like the
/// desktop badge, after a red `PROD` when the name says so.
fn connection_row(name: &str, driver: &str, width: usize) -> Line<'static> {
    let (code, color) = driver_code(driver);
    let mut right = Vec::with_capacity(2);
    if name.to_ascii_lowercase().contains("prod") {
        right.push(Span::styled(
            "PROD ",
            Style::default()
                .fg(palette::error())
                .add_modifier(Modifier::BOLD),
        ));
    }
    right.push(Span::styled(
        code,
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    ));
    let avail = width.saturating_sub(2);
    let right_w: usize = right.iter().map(|s| s.content.chars().count()).sum();
    let name = truncate(name, avail.saturating_sub(right_w + 1));
    row(
        name,
        Style::default().fg(palette::foreground()),
        right,
        width,
    )
}

fn driver_code(driver: &str) -> (String, ratatui::style::Color) {
    match driver {
        "postgres" => ("PG".into(), palette::accent()),
        "mysql" => ("MY".into(), palette::amber()),
        "sqlite" => ("SL".into(), palette::success()),
        other => (
            other.chars().take(2).collect::<String>().to_uppercase(),
            palette::secondary(),
        ),
    }
}

/// ` KEY      value ` — the key styled like a `{{ref}}` in a block, the
/// value muted. A long value gives way to the key, down to half the row.
fn var_row(key: &str, value: &str, width: usize) -> Line<'static> {
    let avail = width.saturating_sub(2);
    let value_w = value.chars().count();
    let key_cap = if value_w == 0 {
        avail
    } else {
        avail.saturating_sub(value_w.min(avail / 2) + 1)
    };
    let key = truncate(key, key_cap);
    let room = avail.saturating_sub(key.chars().count() + 1);
    let value = truncate(value, room);
    row(
        key,
        crate::ui::blocks::token_style::token_style("httui.env_var", &[], ""),
        vec![Span::styled(value, Style::default().fg(palette::muted()))],
        width,
    )
}

/// ` name` then `right` flush with the row's last-but-one column.
fn row(name: String, name_style: Style, right: Vec<Span<'static>>, width: usize) -> Line<'static> {
    let used = name.chars().count()
        + right
            .iter()
            .map(|s| s.content.chars().count())
            .sum::<usize>();
    let pad = width.saturating_sub(2).saturating_sub(used);
    let mut spans = vec![
        Span::raw(" "),
        Span::styled(name, name_style),
        Span::raw(" ".repeat(pad)),
    ];
    spans.extend(right);
    Line::from(spans)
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

    fn text_at(buf: &Buffer, y: u16) -> String {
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
        assert!(text_at(&buf, 0).starts_with("───"));
        assert_eq!(
            text_at(&buf, 1),
            format!(" CONNECTIONS 4{}Alt-P ", " ".repeat(9))
        );
        assert_eq!(text_at(&buf, 2), format!(" prod{}PROD PG ", " ".repeat(16)));
        assert_eq!(text_at(&buf, 3), format!(" local{}SL ", " ".repeat(20)));
        assert_eq!(text_at(&buf, 4), format!(" cache{}MY ", " ".repeat(20)));
        assert_eq!(
            text_at(&buf, 6),
            format!(" VARIABLES 5{}Alt-I ", " ".repeat(11))
        );
        assert_eq!(
            text_at(&buf, 7),
            format!(" BASE{}http://x ", " ".repeat(15))
        );
        assert_eq!(text_at(&buf, 8), format!(" TOKEN{}•••••• ", " ".repeat(16)));
        assert_eq!(text_at(&buf, 9), format!(" A{}1 ", " ".repeat(25)));
        assert_eq!(buf[(1, 1)].fg, palette::secondary(), "title");
        assert_eq!(buf[(23, 1)].fg, palette::accent(), "page key");
        assert_eq!(buf[(1, 2)].fg, palette::foreground(), "connection name");
        assert_eq!(buf[(21, 2)].fg, palette::error(), "PROD");
        assert_eq!(buf[(26, 2)].fg, palette::accent(), "postgres");
        assert_eq!(buf[(26, 3)].fg, palette::success(), "sqlite");
        assert_eq!(buf[(26, 4)].fg, palette::amber(), "mysql");
        let key = crate::ui::blocks::token_style::token_style("httui.env_var", &[], "A");
        assert_eq!(Some(buf[(1, 7)].fg), key.fg, "var key like a ref");
        assert!(buf[(1, 7)].modifier.contains(Modifier::BOLD));
        assert_eq!(buf[(20, 7)].fg, palette::muted(), "value");
    }

    #[test]
    fn empty_sections_keep_their_header_and_say_why() {
        let summary = SidebarSummary::default();
        let p = panel(&summary, false);
        assert_eq!(p.height(), 6);
        let buf = draw(&p, 29);
        assert_eq!(
            text_at(&buf, 1),
            format!(" CONNECTIONS{}Alt-P ", " ".repeat(11))
        );
        assert_eq!(text_at(&buf, 2).trim_end(), " no connections");
        assert_eq!(text_at(&buf, 5).trim_end(), " no active environment");
        let p = panel(&summary, true);
        assert_eq!(text_at(&draw(&p, 29), 5).trim_end(), " no variables");
    }

    #[test]
    fn long_values_are_cut_before_the_name() {
        let summary = SidebarSummary {
            connections: Vec::new(),
            vars: vec![var("BASE_URL", "http://localhost:8080/api/v1", false)],
        };
        let buf = draw(&panel(&summary, true), 29);
        assert_eq!(text_at(&buf, 5), " BASE_URL http://localhost:… ");
    }

    #[test]
    fn a_narrow_sidebar_drops_the_key_and_squeezes_rows() {
        let summary = SidebarSummary {
            connections: vec![conn("a-very-long-connection-name", "postgres")],
            vars: Vec::new(),
        };
        let buf = draw(&panel(&summary, true), 12);
        assert_eq!(text_at(&buf, 1), " CONNECTIONS");
        assert_eq!(text_at(&buf, 2), " a-very… PG ");
    }

    #[test]
    fn unknown_drivers_show_their_first_letters() {
        assert_eq!(driver_code("mongo"), ("MO".into(), palette::secondary()));
        assert_eq!(driver_code("sqlite").0, "SL");
    }

    #[test]
    fn truncate_handles_the_edges() {
        assert_eq!(truncate("abc", 3), "abc");
        assert_eq!(truncate("abcd", 3), "ab…");
        assert_eq!(truncate("abcd", 0), "");
    }
}
