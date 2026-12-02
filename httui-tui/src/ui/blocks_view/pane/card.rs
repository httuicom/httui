//! A BLOCKS pane draws its block in the DOC card: the shared rounded
//! frame, header and status footer from `ui::blocks`, with the block's
//! regions in between. Each region opens with a tab row and a rule, as
//! the DOC result panel does; focus reads only off the active tab,
//! underlined in the accent color — no region background.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::Span,
    Frame,
};

use crate::ui::blocks::result_tabs::render_result_separator;
use crate::ui::blocks::tab_row::{render_tab_row, TabCell, TabStyles};
use crate::ui::palette;

/// Body rows the regions keep before the "used by" lines are dropped:
/// two regions' tab row and rule plus a line of content each.
const MIN_BODY_ROWS: u16 = 6;

/// Where the card's rows go inside its border.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CardRows {
    pub header: Rect,
    /// The HTTP request line (`GET https://…`), under the header.
    pub line: Option<Rect>,
    /// The regions.
    pub body: Rect,
    /// The "used by" lines; zero rows when they don't fit.
    pub usage: Rect,
    /// The status footer, from three rows up.
    pub footer: Option<Rect>,
}

/// Lay the card's rows out in `inner` (at least one row tall): header
/// on top, footer at the bottom, then the request line and the "used
/// by" lines (`usage` rows) while the regions keep room.
pub(super) fn card_rows(inner: Rect, has_line: bool, usage: u16) -> CardRows {
    let row = |y: u16| Rect {
        y,
        height: 1,
        ..inner
    };
    let mut top = inner.y;
    let mut bottom = inner.y.saturating_add(inner.height);
    let header = row(top);
    top = top.saturating_add(1).min(bottom);
    let footer = (inner.height >= 3).then(|| {
        bottom -= 1;
        row(bottom)
    });
    let line = (has_line && top < bottom).then(|| {
        top += 1;
        row(top - 1)
    });
    let room = bottom - top;
    let usage_h = if room >= usage.saturating_add(MIN_BODY_ROWS) {
        usage
    } else {
        0
    };
    CardRows {
        header,
        line,
        body: Rect {
            y: top,
            height: room - usage_h,
            ..inner
        },
        usage: Rect {
            y: bottom - usage_h,
            height: usage_h,
            ..inner
        },
        footer,
    }
}

/// `area` inset one column each side and `top` rows down: where a
/// card row's content sits, off the border.
pub(super) fn inset(area: Rect, top: u16) -> Rect {
    let top = top.min(area.height);
    Rect {
        x: area.x.saturating_add(1),
        y: area.y.saturating_add(top),
        width: area.width.saturating_sub(2),
        height: area.height - top,
    }
}

/// Tab styles of a region: its active tab underlined in the accent
/// color while it has the focus, bold otherwise; inactive tabs plain,
/// muted when they have nothing to show.
pub(super) fn region_tab_styles(focused: bool) -> TabStyles {
    let active = if focused {
        Style::default()
            .fg(palette::accent())
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
    } else {
        Style::default()
            .fg(palette::foreground())
            .add_modifier(Modifier::BOLD)
    };
    TabStyles {
        active,
        inactive: Style::default().fg(palette::secondary()),
        empty: Style::default().fg(palette::muted()),
        detail: Style::default().fg(palette::muted()),
    }
}

/// Paint a region's tab row and the rule under it, `right` flush right
/// on the tab row. Returns where its content goes.
pub(super) fn region_chrome(
    frame: &mut Frame,
    area: Rect,
    cells: &[TabCell],
    active: usize,
    focused: bool,
    right: Vec<Span<'static>>,
) -> Rect {
    let row = |dy: u16| Rect {
        y: area.y.saturating_add(dy),
        height: 1,
        ..area
    };
    if area.height >= 1 {
        render_tab_row(
            frame,
            row(0),
            cells,
            active,
            region_tab_styles(focused),
            right,
        );
    }
    if area.height >= 2 {
        render_result_separator(frame, row(1));
    }
    inset(area, 2)
}

/// The live run's label (`▶ HTTP · 1.2s`) for the end of an output
/// region's tab row; nothing when no run is going.
pub(super) fn running_spans(running: Option<&str>) -> Vec<Span<'static>> {
    let Some(label) = running else {
        return Vec::new();
    };
    vec![
        Span::styled(
            label.to_string(),
            Style::default()
                .fg(palette::amber())
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
    ]
}

/// Style of the focused field: accent and underlined, so it reads with
/// no background behind it.
pub(super) fn focus_style() -> Style {
    Style::default()
        .fg(palette::accent())
        .add_modifier(Modifier::UNDERLINED)
}

#[cfg(test)]
#[path = "card_tests.rs"]
mod tests;
