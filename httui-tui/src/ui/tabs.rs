//! Top tab bar — the app's only one. Renders one row showing every
//! open tab; the active one stands out via reversed colors. A tab is
//! named after its focused pane: the note's file name, or for a BLOCKS
//! pane the block's kind and alias (`SQL db1`, `POST req2`).
//!
//! Layout note: the bar is only drawn when more than one tab is open;
//! a single-tab session keeps the editor full-height.

use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    symbols,
    text::Line,
    widgets::Tabs,
    Frame,
};

use crate::app::{AppView, BlockIndex, BlockRef, TabBar, TabMark};
use crate::pane::TabState;

/// What a tab is called, in the bar and in the tab picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabTitle {
    pub name: String,
    pub mark: TabMark,
}

/// The tab's name. `long` names a note by its vault path instead of its
/// file name, and a block by its note too (`POST req2 · api.md`), for
/// lists where the short form could be ambiguous.
pub fn title(tab: &TabState, index: Option<&BlockIndex>, long: bool) -> TabTitle {
    let leaf = tab.active_leaf();
    if leaf.view == AppView::Blocks {
        let mark = if leaf.block_draft.is_some() {
            TabMark::Draft
        } else {
            TabMark::Clean
        };
        return TabTitle {
            name: block_name(leaf.block_selected, index, long),
            mark,
        };
    }
    let name = match leaf.document_path.as_ref() {
        Some(p) if long => p.display().to_string(),
        Some(p) => crate::app::file_name(p),
        None => "(no name)".into(),
    };
    let mark = if leaf.document.as_ref().is_some_and(|d| d.is_dirty()) {
        TabMark::Dirty
    } else {
        TabMark::Clean
    };
    TabTitle { name, mark }
}

/// `{kind} {alias}`; `untitled` for the empty BLOCKS state or a block
/// the index no longer has.
fn block_name(selected: Option<BlockRef>, index: Option<&BlockIndex>, long: bool) -> String {
    let found = selected.zip(index).and_then(|(sel, idx)| {
        let file = idx.files.get(sel.file_idx)?;
        Some((file, file.blocks.get(sel.block_idx)?))
    });
    let Some((file, block)) = found else {
        return "untitled".into();
    };
    let kind = super::tree::kind_label(&block.block_type, block.method.as_deref()).0;
    let alias = block
        .alias
        .as_deref()
        .filter(|a| !a.is_empty())
        .unwrap_or("untitled");
    if long {
        format!("{kind} {alias} · {}", file.display)
    } else {
        format!("{kind} {alias}")
    }
}

pub fn render(frame: &mut Frame, area: Rect, tabs: &TabBar, index: Option<&BlockIndex>) {
    let titles: Vec<Line<'static>> = tabs
        .tabs
        .iter()
        .enumerate()
        .map(|(i, tab)| {
            let t = title(tab, index, false);
            // A note's `*` mirrors the tab picker and the status bar's
            // file segment; a block's `•` mirrors its card header.
            let mark = match t.mark {
                TabMark::Clean => "",
                TabMark::Dirty => "*",
                TabMark::Draft => " •",
            };
            Line::from(format!(" {} {}{} ", i + 1, t.name, mark))
        })
        .collect();

    let widget = Tabs::new(titles)
        .select(tabs.active())
        .style(Style::default().fg(crate::ui::palette::muted()))
        .highlight_style(
            Style::default()
                .fg(crate::ui::palette::popup_bg())
                .bg(Color::LightCyan)
                .add_modifier(Modifier::BOLD),
        )
        .divider(symbols::line::VERTICAL);
    frame.render_widget(widget, area);
}

#[cfg(test)]
#[path = "tabs_tests.rs"]
mod tests;
