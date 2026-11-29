pub mod appimage;
pub mod mac;
pub mod package;

use std::io;
use std::path::Path;

/// Prefix of the scratch entries created next to the install target.
const STAGING_PREFIX: &str = ".httui-update-";

/// Scratch dir readable only by the current user, so nobody else can
/// swap verified bytes before they are installed.
fn private_tempdir_in(dir: &Path) -> io::Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(STAGING_PREFIX);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    builder.tempdir_in(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn staging_dirs_are_private_and_prefixed() {
        use std::os::unix::fs::PermissionsExt;
        let parent = tempfile::tempdir().unwrap();
        let staging = private_tempdir_in(parent.path()).unwrap();
        let name = staging.path().file_name().unwrap().to_string_lossy();
        assert!(name.starts_with(STAGING_PREFIX), "{name}");
        let mode = std::fs::metadata(staging.path())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700);
    }
}
