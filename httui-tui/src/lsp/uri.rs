//! `file://` URIs for note paths.

use std::path::Path;

/// `file://` URI of an absolute path. Everything outside the RFC 3986
/// unreserved set (plus `/`) is percent-encoded byte by byte, which the
/// server decodes back to the path it matches stored results against.
pub fn file_uri(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut out = String::with_capacity(raw.len() + 8);
    out.push_str("file://");
    if !raw.starts_with('/') {
        out.push('/');
    }
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_paths_pass_through() {
        assert_eq!(
            file_uri(Path::new("/vault/api/users.md")),
            "file:///vault/api/users.md"
        );
    }

    #[test]
    fn spaces_and_non_ascii_are_percent_encoded() {
        assert_eq!(
            file_uri(Path::new("/my vault/notá.md")),
            "file:///my%20vault/not%C3%A1.md"
        );
    }

    #[test]
    fn relative_paths_still_get_a_root_slash() {
        assert_eq!(file_uri(Path::new("c:/v/n.md")), "file:///c%3A/v/n.md");
    }
}
