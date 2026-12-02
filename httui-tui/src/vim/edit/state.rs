//! Parser and session state for the commands of this module tree,
//! kept apart from the core `VimState` fields.

use crate::buffer::Cursor;
use crate::input::types::{Operator, Transform};
use crate::vim::search::Offset;
use crate::vim::surround;

#[derive(Debug, Clone, Default)]
pub struct EditState {
    /// `r` (normal or visual) is waiting for its replacement char.
    pub pending_replace: bool,
    /// `g~` / `gu` / `gU` / `>` / `<` is waiting for its motion or text
    /// object. The operator grammar parses that under a placeholder
    /// `y` in `pending_operator`.
    pub pending_transform: Option<Transform>,
    /// An operator handed to the `/` / `?` prompt (`d/pat<CR>`); it runs
    /// with the search as its motion once the pattern is entered.
    pub search_operator: Option<(Operator, usize)>,
    /// Offset of the last search (`/pat/e`), reused by `n` / `N`.
    pub search_offset: Offset,
    /// Replace mode (`R`): the chars overwritten so far, `None` where
    /// the line was extended, so `<BS>` can put them back.
    pub replaced: Option<Vec<Option<char>>>,
    /// The moving end of the visual selection as of the last key, so
    /// `gv` restores both ends.
    pub visual_end: Option<Cursor>,
    /// Keys a surround command is still reading.
    pub surround: Option<surround::Keys>,
    /// The surround command waiting for its surrounding char.
    pub surround_job: Option<Box<surround::Job>>,
    /// The surround command waiting at its prompts.
    pub surround_prompt: Option<Box<surround::Prompting>>,
}

impl EditState {
    pub fn reset_pending(&mut self) {
        self.pending_replace = false;
        self.pending_transform = None;
        self.surround = None;
        self.surround_job = None;
        self.surround_prompt = None;
    }

    pub fn busy(&self) -> bool {
        self.pending_replace || self.pending_transform.is_some() || self.surround.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_clears_only_the_pending_keys() {
        let mut s = EditState {
            pending_replace: true,
            pending_transform: Some(Transform::Upper),
            search_offset: Offset::End(1),
            ..EditState::default()
        };
        assert!(s.busy());
        s.reset_pending();
        assert!(!s.busy());
        assert_eq!(s.search_offset, Offset::End(1));
    }

    #[test]
    fn a_pending_surround_is_busy_until_reset() {
        let mut s = EditState {
            surround: Some(surround::Keys::Char),
            surround_job: Some(Box::new(surround::Job::DeleteInput { count: 1 })),
            ..EditState::default()
        };
        assert!(s.busy());
        s.reset_pending();
        assert!(!s.busy());
        assert!(s.surround_job.is_none() && s.surround_prompt.is_none());
    }
}
