use std::fs;
use std::io::{self, Write};
use std::path::Path;

use super::STAGING_PREFIX;
use crate::update::error::{io_at, UpdateError, UpdateResult};

pub const PERMISSION_HINT: &str =
    "Re-run with sufficient permissions, or move the AppImage to a directory you own.";

/// Atomically replaces the AppImage at `target` with `image` (verified
/// bytes). A symlinked `target` keeps its link; the file behind it is
/// replaced.
pub fn install_appimage(target: &Path, image: &[u8]) -> UpdateResult<()> {
    let target = fs::canonicalize(target).map_err(|e| io_at(e, target, PERMISSION_HINT))?;
    let dir = target.parent().ok_or_else(|| {
        UpdateError::Install(format!("{} has no parent directory", target.display()))
    })?;
    // Written next to the target so the final rename stays on one
    // filesystem and is atomic.
    let mut staged = tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .tempfile_in(dir)
        .map_err(|e| io_at(e, dir, PERMISSION_HINT))?;
    staged.write_all(image)?;
    staged.as_file().sync_all()?;
    make_executable(staged.path())?;
    staged
        .persist(&target)
        .map_err(|e| io_at(e.error, &target, PERMISSION_HINT))?;
    Ok(())
}

#[cfg(unix)]
fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leftovers(dir: &Path) -> usize {
        fs::read_dir(dir)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(STAGING_PREFIX)
            })
            .count()
    }

    #[test]
    fn replaces_the_file_atomically_and_marks_it_executable() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("httui.AppImage");
        fs::write(&target, "old").unwrap();

        install_appimage(&target, b"new image").unwrap();

        assert_eq!(fs::read(&target).unwrap(), b"new image");
        assert_eq!(leftovers(dir.path()), 0);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&target).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_target_keeps_the_link() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("httui-0.4.6.AppImage");
        fs::write(&real, "old").unwrap();
        let link = dir.path().join("httui.AppImage");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        install_appimage(&link, b"new").unwrap();

        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read(&real).unwrap(), b"new");
    }

    #[cfg(unix)]
    #[test]
    fn root_directory_target_is_rejected() {
        let err = install_appimage(Path::new("/"), b"x").unwrap_err();
        assert!(err.to_string().contains("no parent directory"), "{err}");
    }

    #[test]
    fn missing_target_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let err = install_appimage(&dir.path().join("gone.AppImage"), b"x").unwrap_err();
        assert!(matches!(err, UpdateError::Install(_)), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn unwritable_directory_reports_a_permission_hint() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("httui.AppImage");
        fs::write(&target, "old").unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
        let writable_anyway = fs::write(dir.path().join("probe"), "").is_ok();

        let result = install_appimage(&target, b"new");
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
        if writable_anyway {
            return; // running as root: permissions are not enforced
        }
        let err = result.unwrap_err();
        assert!(matches!(err, UpdateError::PermissionDenied { .. }), "{err}");
        assert_eq!(fs::read(&target).unwrap(), b"old");
    }
}
