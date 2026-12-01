//! State a few motions read from outside the document: the last search
//! (`n` as a motion, `gn`, `d/pat<CR>`) and the visible rows (`H`,
//! `M`, `L`). The dispatcher refreshes it before every action, so a
//! `.` replay sees the state of its own time, as vim re-evaluates
//! those motions on repeat.

use std::cell::RefCell;

use crate::app::App;
use crate::vim::search::Offset;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MotionEnv {
    pub search: Option<SearchEnv>,
    pub viewport_top: u16,
    /// 0 when the pane has not been laid out: everything is visible.
    pub viewport_height: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchEnv {
    pub pattern: String,
    pub forward: bool,
    pub offset: Offset,
}

thread_local! {
    static ENV: RefCell<MotionEnv> = RefCell::new(MotionEnv::default());
}

pub fn set(env: MotionEnv) {
    ENV.with(|e| *e.borrow_mut() = env);
}

pub fn get() -> MotionEnv {
    ENV.with(|e| e.borrow().clone())
}

/// Capture the env from the app's vim state and focused pane.
pub fn refresh(app: &App) {
    let (viewport_top, viewport_height) = app
        .active_pane()
        .map_or((0, 0), |p| (p.viewport_top, p.viewport_height));
    set(MotionEnv {
        search: app.vim.last_search.clone().map(|pattern| SearchEnv {
            pattern,
            forward: app.vim.last_search_forward,
            offset: app.vim.edit.search_offset,
        }),
        viewport_top,
        viewport_height,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_then_get_round_trips() {
        let env = MotionEnv {
            search: Some(SearchEnv {
                pattern: "x".into(),
                forward: false,
                offset: Offset::None,
            }),
            viewport_top: 3,
            viewport_height: 10,
        };
        set(env.clone());
        assert_eq!(get(), env);
        set(MotionEnv::default());
        assert_eq!(get().search, None);
    }
}
