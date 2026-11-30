//! Terminal output to styled lines: SGR color / weight codes become
//! span styles, other escape sequences (cursor moves, erase, titles) are
//! dropped, a carriage return keeps only what was written after it (a
//! progress bar's last state) and tabs expand to 8-column stops. The
//! colors are the ones the program asked for, not theme choices.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

const TAB_STOP: usize = 8;

/// `text` split into lines, each styled from `base` plus its escape codes.
/// SGR state carries across lines, as it does in a terminal.
pub fn lines(text: &str, base: Style) -> Vec<Line<'static>> {
    let mut style = base;
    text.split('\n')
        .map(|raw| {
            let raw = raw.strip_suffix('\r').unwrap_or(raw);
            let visible = raw.rsplit('\r').next().unwrap_or(raw);
            parse_line(visible, base, &mut style)
        })
        .collect()
}

fn parse_line(line: &str, base: Style, style: &mut Style) -> Line<'static> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut current = String::new();
    let mut column = 0usize;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => {
                let next = chars.next();
                match next {
                    Some('[') => {
                        let mut params = String::new();
                        let mut fin = None;
                        for p in chars.by_ref() {
                            if ('\u{40}'..='\u{7e}').contains(&p) {
                                fin = Some(p);
                                break;
                            }
                            params.push(p);
                        }
                        if fin == Some('m') {
                            flush(&mut spans, &mut current, *style);
                            *style = apply_sgr(&params, base, *style);
                        }
                    }
                    Some(']') => {
                        // OSC: runs to BEL or ESC '\'.
                        while let Some(p) = chars.next() {
                            if p == '\u{7}' || (p == '\u{1b}' && chars.next_if_eq(&'\\').is_some())
                            {
                                break;
                            }
                        }
                    }
                    _ => {}
                }
            }
            '\t' => {
                let pad = TAB_STOP - column % TAB_STOP;
                current.push_str(&" ".repeat(pad));
                column += pad;
            }
            c if c.is_control() => {}
            c => {
                current.push(c);
                column += 1;
            }
        }
    }
    flush(&mut spans, &mut current, *style);
    Line::from(spans)
}

fn flush(spans: &mut Vec<Span<'static>>, current: &mut String, style: Style) {
    if !current.is_empty() {
        spans.push(Span::styled(std::mem::take(current), style));
    }
}

fn apply_sgr(params: &str, base: Style, mut style: Style) -> Style {
    let codes: Vec<u16> = if params.is_empty() {
        vec![0]
    } else {
        params.split(';').map(|p| p.parse().unwrap_or(0)).collect()
    };
    let mut i = 0;
    while i < codes.len() {
        let code = codes[i];
        match code {
            0 => style = base,
            1 => style = style.add_modifier(Modifier::BOLD),
            2 => style = style.add_modifier(Modifier::DIM),
            3 => style = style.add_modifier(Modifier::ITALIC),
            4 => style = style.add_modifier(Modifier::UNDERLINED),
            7 => style = style.add_modifier(Modifier::REVERSED),
            22 => style = style.remove_modifier(Modifier::BOLD | Modifier::DIM),
            23 => style = style.remove_modifier(Modifier::ITALIC),
            24 => style = style.remove_modifier(Modifier::UNDERLINED),
            27 => style = style.remove_modifier(Modifier::REVERSED),
            30..=37 => style.fg = Some(basic(code - 30)),
            90..=97 => style.fg = Some(basic(code - 90 + 8)),
            39 => style.fg = base.fg,
            40..=47 => style.bg = Some(basic(code - 40)),
            100..=107 => style.bg = Some(basic(code - 100 + 8)),
            49 => style.bg = base.bg,
            38 | 48 => {
                let (color, used) = extended(&codes[i + 1..]);
                if let Some(color) = color {
                    if code == 38 {
                        style.fg = Some(color);
                    } else {
                        style.bg = Some(color);
                    }
                }
                i += used;
            }
            _ => {}
        }
        i += 1;
    }
    style
}

/// `5;n` (256-color) or `2;r;g;b` after a 38 / 48; returns the color and
/// how many codes it consumed.
fn extended(rest: &[u16]) -> (Option<Color>, usize) {
    match rest {
        [5, n, ..] => (Some(Color::Indexed(*n as u8)), 2),
        [2, r, g, b, ..] => (Some(Color::Rgb(*r as u8, *g as u8, *b as u8)), 4),
        _ => (None, rest.len()),
    }
}

fn basic(n: u16) -> Color {
    match n {
        0 => Color::Black,
        1 => Color::Red,
        2 => Color::Green,
        3 => Color::Yellow,
        4 => Color::Blue,
        5 => Color::Magenta,
        6 => Color::Cyan,
        7 => Color::Gray,
        8 => Color::DarkGray,
        9 => Color::LightRed,
        10 => Color::LightGreen,
        11 => Color::LightYellow,
        12 => Color::LightBlue,
        13 => Color::LightMagenta,
        14 => Color::LightCyan,
        _ => Color::White,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(line: &Line<'_>) -> Vec<(String, Style)> {
        line.spans
            .iter()
            .map(|s| (s.content.to_string(), s.style))
            .collect()
    }

    #[test]
    fn plain_text_keeps_the_base_style() {
        let base = Style::default().fg(Color::Red);
        let out = lines("one\ntwo", base);
        assert_eq!(out.len(), 2);
        assert_eq!(spans(&out[1]), vec![("two".into(), base)]);
    }

    #[test]
    fn sgr_codes_style_spans_and_reset() {
        let out = lines("a\u{1b}[1;32mok\u{1b}[0m b", Style::default());
        let s = spans(&out[0]);
        assert_eq!(s[0].0, "a");
        assert_eq!(s[1].0, "ok");
        assert_eq!(s[1].1.fg, Some(Color::Green));
        assert!(s[1].1.add_modifier.contains(Modifier::BOLD));
        assert_eq!(s[2], (" b".into(), Style::default()));
    }

    #[test]
    fn bright_256_and_true_colors() {
        let out = lines(
            "\u{1b}[91mr\u{1b}[38;5;208mo\u{1b}[48;2;1;2;3mx\u{1b}[39;49mz",
            Style::default(),
        );
        let s = spans(&out[0]);
        assert_eq!(s[0].1.fg, Some(Color::LightRed));
        assert_eq!(s[1].1.fg, Some(Color::Indexed(208)));
        assert_eq!(s[2].1.bg, Some(Color::Rgb(1, 2, 3)));
        assert_eq!((s[3].1.fg, s[3].1.bg), (None, None));
    }

    #[test]
    fn style_carries_across_lines() {
        let out = lines("\u{1b}[31mred\nstill red\u{1b}[m", Style::default());
        assert_eq!(spans(&out[1])[0].1.fg, Some(Color::Red));
    }

    #[test]
    fn other_escapes_and_controls_are_dropped() {
        let out = lines(
            "\u{1b}]0;title\u{7}\u{1b}[2Kclean\u{1b}[1G\u{8}\u{1b}]8;;x\u{1b}\\.",
            Style::default(),
        );
        assert_eq!(spans(&out[0]), vec![("clean.".into(), Style::default())]);
    }

    #[test]
    fn carriage_returns_keep_the_last_state_and_tabs_expand() {
        let out = lines("10%\r50%\r100%\r\nab\tc", Style::default());
        assert_eq!(spans(&out[0])[0].0, "100%");
        assert_eq!(spans(&out[1])[0].0, "ab      c");
    }

    #[test]
    fn a_truncated_extended_color_is_ignored() {
        let out = lines("\u{1b}[38;5mx", Style::default());
        assert_eq!(spans(&out[0])[0].1.fg, None);
    }
}
