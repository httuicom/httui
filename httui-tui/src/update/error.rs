use std::io;
use std::path::{Path, PathBuf};

/// Failures of `httui-tui update`. Every variant renders as a single
/// line meant for the terminal.
#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("could not start the HTTP client: {0}")]
    Client(String),

    #[error("request to {url} failed: {message}")]
    Network { url: String, message: String },

    #[error("{url} returned HTTP {status}")]
    HttpStatus { url: String, status: u16 },

    #[error("{url} is larger than the {limit_mb} MB download limit")]
    TooLarge { url: String, limit_mb: u64 },

    #[error("invalid update manifest: {0}")]
    Manifest(String),

    #[error("invalid version {value:?}: {message}")]
    Version { value: String, message: String },

    #[error("the latest release has no download for {0}")]
    NoAsset(String),

    #[error("signature verification failed ({0}); nothing was installed")]
    Signature(String),

    #[error("permission denied for {}. {hint}", .path.display())]
    PermissionDenied { path: PathBuf, hint: String },

    #[error("{0}")]
    Install(String),

    #[error("`{command}` exited with status {code}")]
    PackageManager { command: String, code: i32 },

    #[error("io error: {0}")]
    Io(#[from] io::Error),
}

pub type UpdateResult<T> = Result<T, UpdateError>;

/// Maps an IO failure on `path` to [`UpdateError::PermissionDenied`]
/// (carrying `hint`) when the OS refused access, so the user learns how
/// to retry instead of seeing a raw errno.
pub fn io_at(err: io::Error, path: &Path, hint: &str) -> UpdateError {
    if err.kind() == io::ErrorKind::PermissionDenied {
        UpdateError::PermissionDenied {
            path: path.to_path_buf(),
            hint: hint.to_string(),
        }
    } else {
        UpdateError::Install(format!("{}: {err}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_denied_maps_to_hinted_variant() {
        let err = io_at(
            io::Error::from(io::ErrorKind::PermissionDenied),
            Path::new("/Applications"),
            "Re-run with sudo.",
        );
        assert_eq!(
            err.to_string(),
            "permission denied for /Applications. Re-run with sudo."
        );
    }

    #[test]
    fn other_io_errors_keep_the_path() {
        let err = io_at(
            io::Error::new(io::ErrorKind::NotFound, "gone"),
            Path::new("/tmp/x"),
            "unused",
        );
        assert!(matches!(err, UpdateError::Install(_)));
        assert_eq!(err.to_string(), "/tmp/x: gone");
    }

    #[test]
    fn variants_render_one_line_messages() {
        let cases = [
            (UpdateError::Client("boom".into()), "could not start"),
            (
                UpdateError::HttpStatus {
                    url: "u".into(),
                    status: 404,
                },
                "u returned HTTP 404",
            ),
            (
                UpdateError::PackageManager {
                    command: "sudo dpkg -i x".into(),
                    code: 1,
                },
                "`sudo dpkg -i x` exited with status 1",
            ),
            (UpdateError::Io(io::Error::other("disk")), "io error: disk"),
        ];
        for (err, needle) in cases {
            let text = err.to_string();
            assert!(text.contains(needle), "{text}");
            assert!(!text.contains('\n'), "{text}");
        }
    }
}
