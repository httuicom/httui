//! Vim's character classes for word motions and objects: blank (0),
//! punctuation (1), keyword (2), and the script classes vim's
//! `utf_class` gives CJK and emoji so a run of them is a word of its
//! own. WORD motions fold every non-blank class into 1.

/// Class of `c` for `w` / `b` / `e` (`big == false`) or `W` / `B` /
/// `E` (`big == true`). `'\n'` is the end-of-line NUL: blank.
pub(crate) fn class(c: char, big: bool) -> u32 {
    let cls = utf_class(c);
    if big && cls != 0 {
        1
    } else {
        cls
    }
}

/// `iskeyword` at vim's default (`@,48-57,_,192-255`) plus every
/// alphanumeric char beyond Latin-1.
pub(crate) fn is_keyword(c: char) -> bool {
    utf_class(c) >= 2
}

fn utf_class(c: char) -> u32 {
    let u = c as u32;
    match u {
        0x00 | 0x09 | 0x0a | 0x20 | 0xa0 | 0x2000..=0x200b | 0x3000 => 0,
        0x00..=0xff => {
            if c.is_ascii_alphanumeric() || c == '_' || (0xc0..=0xff).contains(&u) {
                2
            } else {
                1
            }
        }
        0x3001..=0x3020 | 0xff00..=0xff0f => 1,
        0x3040..=0x309f => 0x3040,
        0x30a0..=0x30ff => 0x30a0,
        0x3300..=0x9fff | 0xf900..=0xfaff => 0x4e00,
        0xac00..=0xd7a3 => 0xac00,
        0x2600..=0x27bf | 0x1f000..=0x1faff => 3,
        _ if c.is_alphanumeric() => 2,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_classes() {
        assert_eq!(class(' ', false), 0);
        assert_eq!(class('\t', false), 0);
        assert_eq!(class('\n', true), 0);
        assert_eq!(class('a', false), 2);
        assert_eq!(class('_', false), 2);
        assert_eq!(class('.', false), 1);
        assert_eq!(class('.', true), 1);
        assert_eq!(class('a', true), 1);
    }

    #[test]
    fn latin1_and_scripts() {
        assert_eq!(class('é', false), 2);
        assert_eq!(class('×', false), 2, "vim's 192-255 range");
        assert_eq!(class('¡', false), 1);
        assert_eq!(class('日', false), 0x4e00);
        assert_eq!(class('テ', false), 0x30a0);
        assert_eq!(class('で', false), 0x3040);
        assert_eq!(class('한', false), 0xac00);
        assert_eq!(class('😀', false), 3);
        assert_eq!(class('、', false), 1);
        assert_eq!(class('→', false), 1);
        assert_eq!(class('ж', false), 2);
        assert_eq!(class('\u{3000}', true), 0);
    }

    #[test]
    fn keyword_chars() {
        assert!(is_keyword('x') && is_keyword('9') && is_keyword('_'));
        assert!(is_keyword('日'));
        assert!(!is_keyword('-') && !is_keyword(' '));
    }
}
