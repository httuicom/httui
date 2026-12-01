//! Text / cursor expectations over the shared vim flow kit: 1-based
//! line, 0-based char col as in neovim, so they come straight from it.

use tempfile::TempDir;

use crate::app::App;
use crate::input::vim_flow_test::{cur, keys, lines, run, vim_app};

pub(crate) struct Vim {
    pub app: App,
    _dirs: (TempDir, TempDir),
}

/// A vim-profile app on a note holding `lines`, cursor at `(line, col)`.
pub(crate) async fn vim(buf: &[&str], line: usize, col: usize) -> Vim {
    let (app, data, vault) = vim_app(buf, line, col).await;
    Vim {
        app,
        _dirs: (data, vault),
    }
}

impl Vim {
    pub fn keys(&mut self, text: &str) -> &mut Self {
        keys(&mut self.app, text);
        self
    }

    pub fn lines(&self) -> Vec<String> {
        lines(&self.app)
    }

    pub fn pos(&self) -> (usize, usize) {
        cur(&self.app)
    }

    pub fn reg(&self) -> String {
        self.app.vim.unnamed.text.clone()
    }
}

/// Expect `keys` from `(line, col)` of `lines` to leave `want` with the
/// cursor at `pos`.
pub(crate) async fn check<S: AsRef<str>>(
    buf: &[&str],
    start: (usize, usize),
    text: &str,
    want: &[S],
    pos: (usize, usize),
) {
    let (got, at) = run(buf, start.0, start.1, text).await;
    let want: Vec<&str> = want.iter().map(AsRef::as_ref).collect();
    assert_eq!(got, want, "{text:?} from {start:?}: text");
    assert_eq!(at, pos, "{text:?} from {start:?}: cursor");
}

/// Expect `keys` to only move the cursor to `pos`.
pub(crate) async fn moves(buf: &[&str], start: (usize, usize), text: &str, pos: (usize, usize)) {
    check(buf, start, text, buf, pos).await;
}
