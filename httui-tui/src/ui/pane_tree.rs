//! Pane-tree walk + split geometry: recurse the binary pane tree,
//! carve each split into child rects, and paint the empty-vault
//! placeholder for a lone empty leaf.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};

use crate::app::AppView;
use crate::pane::{Pane, PaneNode, SplitDir};

use super::overlay;
use super::{render_document, render_document_no_cursor};

/// What every leaf painter reads, DOC or BLOCKS. DOC leaves use the
/// shared maps on `blocks` (connection names, result tabs, result
/// scroll) plus the search / cursor flags here.
pub(crate) struct PaneRenderCtx<'a> {
    pub suppress_cursor: bool,
    pub search_pattern: Option<&'a str>,
    pub blocks: crate::ui::blocks_view::BlocksRenderCtx<'a>,
    /// Semantic tokens and diagnostics for the block cards.
    pub lsp: &'a crate::lsp::LspHost,
    pub card_hints: crate::ui::blocks::CardHints,
}

/// Recursively paint a pane tree into `area`, each leaf in its own
/// view. Each leaf's `viewport_height` is updated to match the rect it
/// was given so motions like `Ctrl+D` know how far to jump on the next
/// tick.
///
/// `focused_path` is the path from the current node to the focused
/// leaf, or `None` if focus lives in another subtree. When the path is
/// `Some([])` the current node *is* the focused leaf.
pub(crate) fn render_pane_tree(
    frame: &mut Frame,
    area: Rect,
    node: &mut PaneNode,
    focused_path: Option<&[u8]>,
    ctx: &mut PaneRenderCtx<'_>,
) {
    // The pane picker numbers every leaf, DOC ones included: picking a
    // DOC pane opens the block there in BLOCKS.
    let picker = ctx
        .blocks
        .workspace
        .is_some_and(|w| w.pane_picker.is_some());
    let mut counter = 0usize;
    walk(frame, area, node, focused_path, ctx, picker, &mut counter);
}

fn walk(
    frame: &mut Frame,
    area: Rect,
    node: &mut PaneNode,
    focused_path: Option<&[u8]>,
    ctx: &mut PaneRenderCtx<'_>,
    picker: bool,
    counter: &mut usize,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    match node {
        PaneNode::Leaf(pane) => {
            pane.viewport_height = area.height;
            pane.viewport_width = area.width;
            // A document changed outside the key path (reloaded from
            // disk, edited by a background task) never reaches the
            // motion-time refresh; following here keeps the pan true to
            // the text on screen.
            if let Some(doc) = pane.document.as_ref() {
                pane.viewport_left =
                    crate::app::follow_cursor_x(doc, pane.viewport_left, area.width);
            }
            let is_focused = matches!(focused_path, Some(p) if p.is_empty());
            match pane.view {
                AppView::Blocks => crate::ui::blocks_view::render_leaf(
                    frame,
                    area,
                    pane,
                    is_focused,
                    &mut ctx.blocks,
                    ctx.lsp,
                ),
                AppView::Doc => render_doc_leaf(frame, area, pane, is_focused, ctx),
            }
            if picker {
                crate::ui::blocks_view::paint_picker_overlay(frame, area, *counter + 1);
            }
            *counter += 1;
        }
        PaneNode::Split {
            direction,
            ratio,
            first,
            second,
        } => {
            let (rect_a, rect_b, sep_rect) = split_rect(area, *direction, *ratio);
            // BLOCKS cards bring their own border; a rule between two of
            // them only stacks lines, so their gap stays blank.
            if !(blocks_only(first) && blocks_only(second)) {
                draw_separator(frame, sep_rect, *direction);
            }
            let (path_first, path_second) = match focused_path {
                Some(p) if !p.is_empty() => {
                    let rest = &p[1..];
                    if p[0] == 0 {
                        (Some(rest), None)
                    } else {
                        (None, Some(rest))
                    }
                }
                _ => (None, None),
            };
            walk(frame, rect_a, first, path_first, ctx, picker, counter);
            walk(frame, rect_b, second, path_second, ctx, picker, counter);
        }
    }
}

/// A DOC leaf: the document with its cursor (focused leaf, unless a
/// prompt owns the cursor) and the visual selection. An empty pane
/// stays blank.
fn render_doc_leaf(
    frame: &mut Frame,
    area: Rect,
    pane: &Pane,
    is_focused: bool,
    ctx: &mut PaneRenderCtx<'_>,
) {
    if is_focused {
        *ctx.blocks.focused_pane = Some(crate::ui::blocks_view::FocusedPane::Doc { area });
    }
    let Some(doc) = pane.document.as_ref() else {
        return;
    };
    let b = &mut ctx.blocks;
    let marks = match pane.document_path.as_deref() {
        Some(path) => {
            let uri = crate::lsp::uri::file_uri(&b.vault.join(path));
            crate::ui::blocks::source::doc_marks(doc, &uri, ctx.lsp)
        }
        None => Default::default(),
    };
    let cards = super::document::CardInputs {
        names: b.connection_names,
        result_tabs: b.result_tabs,
        marks: &marks,
        hints: &ctx.card_hints,
    };
    if is_focused && !ctx.suppress_cursor {
        render_document(
            frame,
            area,
            doc,
            pane.viewport_top,
            pane.viewport_left,
            ctx.search_pattern,
            &cards,
            b.result_viewport_top,
        );
    } else {
        render_document_no_cursor(
            frame,
            area,
            doc,
            pane.viewport_top,
            pane.viewport_left,
            ctx.search_pattern,
            &cards,
            b.result_viewport_top,
        );
    }
    if is_focused {
        if let Some(overlay) = b.visual_overlay {
            overlay::overlay_visual_selection(
                frame,
                area,
                doc,
                pane.viewport_top,
                pane.viewport_left,
                overlay,
            );
        }
    }
}

/// Carve `area` into two child rects plus a 1-cell separator strip.
/// The `ratio` is clamped so neither child gets less than one row /
/// column; the separator is dropped when `area` is too small to fit
/// it.
pub(crate) fn split_rect(area: Rect, dir: SplitDir, ratio: f32) -> (Rect, Rect, Rect) {
    let ratio = ratio.clamp(0.1, 0.9);
    match dir {
        SplitDir::Vertical => {
            let total = area.width;
            let sep_w = if total >= 3 { 1 } else { 0 };
            let usable = total.saturating_sub(sep_w);
            let mut first_w = (usable as f32 * ratio).round() as u16;
            first_w = first_w.clamp(1, usable.saturating_sub(1).max(1));
            let second_w = usable.saturating_sub(first_w);
            let a = Rect {
                x: area.x,
                y: area.y,
                width: first_w,
                height: area.height,
            };
            let sep = Rect {
                x: area.x.saturating_add(first_w),
                y: area.y,
                width: sep_w,
                height: area.height,
            };
            let b = Rect {
                x: area.x.saturating_add(first_w + sep_w),
                y: area.y,
                width: second_w,
                height: area.height,
            };
            (a, b, sep)
        }
        SplitDir::Horizontal => {
            let total = area.height;
            let sep_h = if total >= 3 { 1 } else { 0 };
            let usable = total.saturating_sub(sep_h);
            let mut first_h = (usable as f32 * ratio).round() as u16;
            first_h = first_h.clamp(1, usable.saturating_sub(1).max(1));
            let second_h = usable.saturating_sub(first_h);
            let a = Rect {
                x: area.x,
                y: area.y,
                width: area.width,
                height: first_h,
            };
            let sep = Rect {
                x: area.x,
                y: area.y.saturating_add(first_h),
                width: area.width,
                height: sep_h,
            };
            let b = Rect {
                x: area.x,
                y: area.y.saturating_add(first_h + sep_h),
                width: area.width,
                height: second_h,
            };
            (a, b, sep)
        }
    }
}

/// Every leaf under `node` shows the BLOCKS view.
fn blocks_only(node: &PaneNode) -> bool {
    node.leaf_panes().iter().all(|p| p.view == AppView::Blocks)
}

pub(crate) fn draw_separator(frame: &mut Frame, area: Rect, dir: SplitDir) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let style = Style::default().fg(crate::ui::palette::muted());
    let glyph = match dir {
        SplitDir::Vertical => "│",
        SplitDir::Horizontal => "─",
    };
    let buf = frame.buffer_mut();
    for y in 0..area.height {
        for x in 0..area.width {
            let cell = &mut buf[(area.x + x, area.y + y)];
            cell.set_symbol(glyph);
            cell.set_style(style);
        }
    }
}

/// `tree_key` is the key that opens the file tree; the hint leaves it
/// out when that action is unbound.
pub(crate) fn render_empty_state_inline(
    frame: &mut Frame,
    area: Rect,
    vault: &std::path::Path,
    tree_key: &str,
) {
    let vault = vault.to_string_lossy().into_owned();
    let hint = if tree_key.is_empty() {
        "Create a note from the file tree (`a`) or open one.".to_string()
    } else {
        format!("Create a note from the file tree ({tree_key}, then `a`) or open one.")
    };
    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            "This vault has no markdown files yet.",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            format!("vault: {vault}"),
            Style::default().add_modifier(Modifier::DIM),
        )),
        Line::from(""),
        Line::from(Span::styled(
            hint,
            Style::default().add_modifier(Modifier::DIM),
        )),
    ];
    let block = Block::default().borders(Borders::ALL).title("httui-tui");
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

#[cfg(test)]
#[path = "pane_tree_pan_tests.rs"]
mod pan_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Document;
    use crate::pane::{Pane, PaneNode, SplitDir};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use std::collections::HashMap;
    use std::path::PathBuf;

    type ConnectionNamesAlias = crate::ui::blocks::ConnectionNames;

    // ---- split_rect: pure math, no App / backend -------------------

    #[test]
    pub(crate) fn split_rect_vertical_carves_two_children_plus_separator() {
        let area = Rect::new(0, 0, 100, 30);
        let (a, b, sep) = split_rect(area, SplitDir::Vertical, 0.5);
        assert_eq!(sep.width, 1, "separator strip is 1 col wide");
        assert_eq!(a.height, 30);
        assert_eq!(b.height, 30);
        // a + sep + b reconstitutes the usable width.
        assert_eq!(a.width + sep.width + b.width, 100);
        assert_eq!(sep.x, a.x + a.width);
        assert_eq!(b.x, a.x + a.width + sep.width);
    }

    #[test]
    pub(crate) fn split_rect_horizontal_carves_top_and_bottom() {
        let area = Rect::new(2, 4, 40, 50);
        let (a, b, sep) = split_rect(area, SplitDir::Horizontal, 0.5);
        assert_eq!(sep.height, 1);
        assert_eq!(a.width, 40);
        assert_eq!(b.width, 40);
        assert_eq!(a.height + sep.height + b.height, 50);
        assert_eq!(sep.y, a.y + a.height);
        assert_eq!(b.y, a.y + a.height + sep.height);
    }

    #[test]
    pub(crate) fn split_rect_drops_separator_when_too_small_vertical() {
        // width < 3 → sep_w = 0.
        let (a, b, sep) = split_rect(Rect::new(0, 0, 2, 10), SplitDir::Vertical, 0.5);
        assert_eq!(sep.width, 0);
        assert_eq!(a.width + b.width, 2);
    }

    #[test]
    pub(crate) fn split_rect_drops_separator_when_too_small_horizontal() {
        let (a, b, sep) = split_rect(Rect::new(0, 0, 10, 2), SplitDir::Horizontal, 0.5);
        assert_eq!(sep.height, 0);
        assert_eq!(a.height + b.height, 2);
    }

    #[test]
    pub(crate) fn split_rect_clamps_ratio_low_extreme() {
        // ratio 0.0 clamps to 0.1 — first child stays ≥ 1 col.
        let (a, _b, _s) = split_rect(Rect::new(0, 0, 100, 10), SplitDir::Vertical, 0.0);
        assert!(a.width >= 1, "first width clamped to ≥1: {}", a.width);
        let usable = 100 - 1;
        assert_eq!(a.width, ((usable as f32) * 0.1).round() as u16);
    }

    #[test]
    pub(crate) fn split_rect_clamps_ratio_high_extreme() {
        // ratio 1.0 clamps to 0.9; first never eats the entire usable
        // width.
        let (a, b, _s) = split_rect(Rect::new(0, 0, 100, 10), SplitDir::Vertical, 1.0);
        assert!(a.width < 100);
        assert!(b.width >= 1 || a.width <= 98);
    }

    #[test]
    pub(crate) fn split_rect_handles_minimum_three_wide() {
        // Exactly 3 wide is the boundary where the separator survives.
        let (a, b, sep) = split_rect(Rect::new(0, 0, 3, 5), SplitDir::Vertical, 0.5);
        assert_eq!(sep.width, 1);
        assert_eq!(a.width + sep.width + b.width, 3);
        assert!(a.width >= 1);
    }

    #[test]
    pub(crate) fn split_rect_horizontal_ratio_clamp_keeps_first_row() {
        let (a, _b, _s) = split_rect(Rect::new(0, 0, 10, 100), SplitDir::Horizontal, 0.0);
        assert!(a.height >= 1);
    }

    // ---- render harness for the tree walk --------------------------

    fn doc(md: &str) -> Document {
        Document::from_markdown(md).unwrap()
    }

    fn leaf_with_doc(md: &str) -> PaneNode {
        PaneNode::Leaf(Pane::new(doc(md), PathBuf::from("a.md")))
    }

    /// Paint `node` with empty shared maps and no BLOCKS workspace.
    fn paint(node: &mut PaneNode, focused: Option<&[u8]>, area: Rect, w: u16, h: u16) -> String {
        let lsp = crate::lsp::LspHost::default();
        paint_buffer(node, focused, area, (w, h), &lsp)
            .content()
            .iter()
            .map(|c| c.symbol().to_string())
            .collect()
    }

    fn paint_buffer(
        node: &mut PaneNode,
        focused: Option<&[u8]>,
        area: Rect,
        (w, h): (u16, u16),
        lsp: &crate::lsp::LspHost,
    ) -> ratatui::buffer::Buffer {
        let backend = TestBackend::new(w, h);
        let mut terminal = Terminal::new(backend).unwrap();
        let names: ConnectionNamesAlias = HashMap::new();
        let mut rvt: HashMap<usize, u16> = HashMap::new();
        let result_tabs: HashMap<crate::buffer::block::BlockId, crate::app::ResultPanelTab> =
            HashMap::new();
        let mut popup = None;
        let vault = PathBuf::from("/tmp/vault");
        terminal
            .draw(|f| {
                let mut ctx = PaneRenderCtx {
                    suppress_cursor: false,
                    search_pattern: None,
                    blocks: crate::ui::blocks_view::BlocksRenderCtx {
                        vault: &vault,
                        workspace: None,
                        connection_names: &names,
                        result_tabs: &result_tabs,
                        result_viewport_top: &mut rvt,
                        visual_overlay: None,
                        running: None,
                        popup_cursor_cell: &mut popup,
                        focused_pane: &mut None,
                        layout: Default::default(),
                        hints: Default::default(),
                    },
                    lsp,
                    card_hints: Default::default(),
                };
                render_pane_tree(f, area, node, focused, &mut ctx);
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn render_tree(node: &mut PaneNode, focused: Option<&[u8]>, w: u16, h: u16) -> String {
        paint(node, focused, Rect::new(0, 0, w, h), w, h)
    }

    #[test]
    fn render_pane_tree_zero_area_is_a_noop() {
        let mut node = leaf_with_doc("hello\n");
        let text = paint(&mut node, Some(&[]), Rect::new(0, 0, 0, 0), 1, 1);
        assert_eq!(text, " ", "nothing painted");
    }

    #[test]
    fn each_leaf_paints_in_its_own_view() {
        let mut blocks = Pane::new(doc("RIGHTDOC\n"), PathBuf::from("a.md"));
        blocks.view = AppView::Blocks;
        let mut node = PaneNode::Split {
            direction: SplitDir::Vertical,
            ratio: 0.5,
            first: Box::new(leaf_with_doc("LEFTDOC\n")),
            second: Box::new(PaneNode::Leaf(blocks)),
        };
        let text = render_tree(&mut node, Some(&[1]), 100, 8);
        assert!(
            text.contains("LEFTDOC"),
            "DOC leaf paints its note: {text:?}"
        );
        assert!(
            !text.contains("RIGHTDOC"),
            "BLOCKS leaf hides the note: {text:?}"
        );
        assert!(
            text.contains("Select a block"),
            "BLOCKS empty state: {text:?}"
        );
    }

    fn blocks_leaf(text: &str) -> PaneNode {
        let mut pane = Pane::new(doc(text), PathBuf::from("a.md"));
        pane.view = AppView::Blocks;
        PaneNode::Leaf(pane)
    }

    fn split(direction: SplitDir, first: PaneNode, second: PaneNode) -> PaneNode {
        PaneNode::Split {
            direction,
            ratio: 0.5,
            first: Box::new(first),
            second: Box::new(second),
        }
    }

    #[test]
    fn a_split_of_blocks_panes_leaves_its_gap_blank() {
        let mut side = split(SplitDir::Vertical, blocks_leaf("a\n"), blocks_leaf("b\n"));
        let text = render_tree(&mut side, Some(&[0]), 100, 8);
        assert!(!text.contains('│'), "no divider between cards: {text:?}");
        let mut stacked = split(SplitDir::Horizontal, blocks_leaf("a\n"), blocks_leaf("b\n"));
        let text = render_tree(&mut stacked, Some(&[0]), 100, 9);
        assert!(!text.contains('─'), "no rule between cards: {text:?}");
    }

    #[test]
    fn a_split_with_a_doc_pane_keeps_its_divider() {
        let mut mixed = split(SplitDir::Vertical, leaf_with_doc("x\n"), blocks_leaf("b\n"));
        assert!(render_tree(&mut mixed, Some(&[0]), 100, 8).contains('│'));
        let mut nested = split(
            SplitDir::Vertical,
            blocks_leaf("a\n"),
            split(
                SplitDir::Horizontal,
                blocks_leaf("b\n"),
                leaf_with_doc("y\n"),
            ),
        );
        assert!(
            render_tree(&mut nested, Some(&[0]), 100, 9).contains('│'),
            "a DOC pane anywhere on a side keeps the outer divider"
        );
    }

    #[test]
    fn render_pane_tree_focused_leaf_paints_prose_and_sets_viewport_height() {
        let mut node = leaf_with_doc("focused content here\n");
        let text = render_tree(&mut node, Some(&[]), 40, 6);
        assert!(text.contains("focused content"), "got: {text:?}");
        if let PaneNode::Leaf(p) = &node {
            assert_eq!(p.viewport_height, 6, "viewport_height updated");
        } else {
            panic!("expected leaf");
        }
    }

    #[test]
    fn render_pane_tree_unfocused_leaf_uses_no_cursor_path() {
        let mut node = leaf_with_doc("unfocused branch\n");
        // focused_path None → not the focused leaf → render_document_no_cursor.
        let text = render_tree(&mut node, None, 40, 5);
        assert!(text.contains("unfocused branch"), "got: {text:?}");
    }

    #[test]
    fn a_doc_leaf_colors_its_cards_from_the_notes_tokens() {
        let md = "```http alias=a\nGET https://x.test\n```\n";
        let mut node = leaf_with_doc(md);
        let uri = crate::lsp::uri::file_uri(&PathBuf::from("/tmp/vault").join("a.md"));
        let mut lsp = crate::lsp::LspHost::default();
        lsp.seed_text(&uri, 1, md);
        let method = crate::lsp::SemanticToken {
            line: 1,
            start: 0,
            length: 3,
            token_type: "httui.http_method".into(),
            modifiers: Vec::new(),
        };
        lsp.seed_tokens(&uri, 1, vec![method]);
        for focused in [Some(&[][..]), None] {
            let buf = paint_buffer(&mut node, focused, Rect::new(0, 0, 40, 8), (40, 8), &lsp);
            let row = |y| (0..40).map(|x| buf[(x, y)].symbol()).collect::<String>();
            let y = (0..8).find(|&y| row(y).contains("│GET https")).unwrap();
            assert_eq!(
                buf[(1, y)].fg,
                crate::ui::blocks::http_panel::method_color("GET")
            );
            assert_eq!(buf[(5, y)].symbol(), "h");
            assert_ne!(buf[(5, y)].fg, buf[(1, y)].fg, "the URL has no token");
        }
    }

    #[test]
    fn render_pane_tree_empty_leaf_leaves_area_blank() {
        let mut node = PaneNode::Leaf(Pane::empty());
        let text = render_tree(&mut node, Some(&[]), 20, 4);
        assert!(text.trim().is_empty(), "expected blank, got: {text:?}");
        if let PaneNode::Leaf(p) = &node {
            assert_eq!(p.viewport_height, 4);
        }
    }

    #[test]
    fn render_pane_tree_vertical_split_paints_both_children_and_separator() {
        let mut node = PaneNode::Split {
            direction: SplitDir::Vertical,
            ratio: 0.5,
            first: Box::new(leaf_with_doc("LEFTSIDE\n")),
            second: Box::new(leaf_with_doc("RIGHTSIDE\n")),
        };
        // Focus path [0] → first child is the focused leaf.
        let text = render_tree(&mut node, Some(&[0]), 60, 6);
        assert!(text.contains("LEFTSIDE"), "left missing: {text:?}");
        assert!(text.contains("RIGHTSIDE"), "right missing: {text:?}");
        // Vertical separator glyph painted somewhere.
        assert!(text.contains('│'), "expected V separator: {text:?}");
    }

    #[test]
    fn render_pane_tree_horizontal_split_paints_separator_and_routes_focus_second() {
        let mut node = PaneNode::Split {
            direction: SplitDir::Horizontal,
            ratio: 0.5,
            first: Box::new(leaf_with_doc("TOPPANE\n")),
            second: Box::new(leaf_with_doc("BOTPANE\n")),
        };
        // Focus path [1] → second child focused (exercises the head==1 arm).
        let text = render_tree(&mut node, Some(&[1]), 50, 8);
        assert!(text.contains("TOPPANE"), "top missing: {text:?}");
        assert!(text.contains("BOTPANE"), "bottom missing: {text:?}");
        assert!(text.contains('─'), "expected H separator: {text:?}");
    }

    #[test]
    fn render_pane_tree_split_with_focus_in_other_subtree() {
        // focused_path None on a split → both children rendered
        // no-cursor (path_first / path_second both None).
        let mut node = PaneNode::Split {
            direction: SplitDir::Vertical,
            ratio: 0.5,
            first: Box::new(leaf_with_doc("AAA\n")),
            second: Box::new(leaf_with_doc("BBB\n")),
        };
        let text = render_tree(&mut node, None, 40, 5);
        assert!(
            text.contains("AAA") && text.contains("BBB"),
            "got: {text:?}"
        );
    }

    // ---- draw_separator + render_empty_state_inline ----------------

    #[test]
    pub(crate) fn draw_separator_zero_size_is_a_noop() {
        let backend = TestBackend::new(4, 4);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|f| {
                draw_separator(f, Rect::new(0, 0, 0, 3), SplitDir::Vertical);
                draw_separator(f, Rect::new(0, 0, 3, 0), SplitDir::Horizontal);
            })
            .unwrap();
        let buf = terminal.backend().buffer().clone();
        // Nothing drawn → still blank.
        assert_eq!(buf.cell((0, 0)).unwrap().symbol(), " ");
    }

    #[test]
    fn render_empty_state_inline_paints_the_no_files_hint() {
        let backend = TestBackend::new(70, 10);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|f| {
                render_empty_state_inline(
                    f,
                    Rect::new(0, 0, 70, 10),
                    std::path::Path::new("/tmp/vault"),
                    "Ctrl-B",
                );
            })
            .unwrap();
        let buf = terminal.backend().buffer().clone();
        let text: String = (0..10)
            .flat_map(|y| (0..70).map(move |x| (x, y)))
            .map(|(x, y)| buf.cell((x, y)).unwrap().symbol().to_string())
            .collect();
        assert!(
            text.contains("no markdown files yet"),
            "hint missing: {text:?}"
        );
        assert!(text.contains("/tmp/vault"), "vault path missing: {text:?}");
        assert!(text.contains("httui-tui"), "title missing: {text:?}");
        assert!(
            text.contains("(Ctrl-B, then `a`)"),
            "tree key missing: {text:?}"
        );
    }

    #[test]
    fn empty_state_hint_drops_an_unbound_tree_key() {
        let mut terminal = Terminal::new(TestBackend::new(70, 10)).unwrap();
        terminal
            .draw(|f| {
                render_empty_state_inline(
                    f,
                    Rect::new(0, 0, 70, 10),
                    std::path::Path::new("/v"),
                    "",
                );
            })
            .unwrap();
        let buf = terminal.backend().buffer().clone();
        let text: String = (0..10)
            .flat_map(|y| (0..70).map(move |x| (x, y)))
            .map(|(x, y)| buf.cell((x, y)).unwrap().symbol().to_string())
            .collect();
        assert!(text.contains("file tree (`a`) or open one"), "{text:?}");
    }
}
