//! Text insertion in insert mode: auto-pairs, autoindent and the
//! Enter-between-brackets expansion (nvim-autopairs behaviour).

use crate::app::App;

pub(crate) fn insert_char(app: &mut App, c: char) {
    use crate::buffer::autopairs::{self, PairOutcome};
    if app.vim.edit.replaced.is_some() {
        super::edit::replace_char(app, c);
        return;
    }
    let auto = app.auto_pairs_active();
    let mut typed = true;
    if let Some(doc) = app.document_mut() {
        let outcome = if auto {
            autopairs::on_insert(c, doc.char_before_cursor(), doc.char_at_cursor())
        } else {
            PairOutcome::Plain
        };
        match outcome {
            PairOutcome::Skip => {
                // Step over the closer instead of duplicating
                // it. Not recorded in the insert session — on
                // `.` replay the pairing re-creates the closer,
                // so replaying the skip would double-advance.
                doc.advance_cursor_char();
                typed = false;
            }
            PairOutcome::Pair(closer) => {
                doc.insert_char_at_cursor(c);
                let between = doc.cursor();
                doc.insert_char_at_cursor(closer);
                doc.set_cursor(between);
            }
            PairOutcome::Plain => doc.insert_char_at_cursor(c),
        }
    }
    if typed {
        app.vim.insert_session.push_char(c);
    }
    // Typing past the pane edge must pan the viewport like a
    // motion would — without this the caret walks off-screen
    // until the next motion refreshes.
    app.refresh_viewport_for_cursor();
}

pub(crate) fn insert_newline(app: &mut App) {
    use crate::buffer::autopairs;
    let auto = app.auto_pairs_active();
    if let Some(doc) = app.document_mut() {
        if auto {
            // Autoindent, plus nvim-autopairs' Enter between an
            // empty bracket pair: `{|}` → `{`, indented caret
            // line, `}` on its own line at the outer indent.
            let indent = doc.line_indent_at_cursor();
            let expand =
                autopairs::expands_on_newline(doc.char_before_cursor(), doc.char_at_cursor());
            doc.insert_newline_at_cursor();
            insert_str(doc, &indent);
            if expand {
                insert_str(doc, autopairs::INDENT_UNIT);
                let caret = doc.cursor();
                doc.insert_newline_at_cursor();
                insert_str(doc, &indent);
                doc.set_cursor(caret);
            }
        } else {
            doc.insert_newline_at_cursor();
        }
    }
    app.vim.insert_session.push_newline();
    app.refresh_viewport_for_cursor();
}

fn insert_str(doc: &mut crate::buffer::Document, text: &str) {
    for c in text.chars() {
        doc.insert_char_at_cursor(c);
    }
}
