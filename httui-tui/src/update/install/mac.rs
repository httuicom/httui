use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;

use super::private_tempdir_in;
use crate::update::error::{io_at, UpdateError, UpdateResult};

pub const PERMISSION_HINT: &str = "Re-run with sufficient permissions (e.g. `sudo httui update`). \
     On macOS, also allow your terminal under System Settings > Privacy & Security > App Management.";

/// Replaces the `.app` at `bundle` with the one inside `archive` (a
/// verified `.app.tar.gz`).
pub fn install_bundle(bundle: &Path, archive: &[u8]) -> UpdateResult<()> {
    install_bundle_with(bundle, archive, |from, to| fs::rename(from, to))
}

fn install_bundle_with(
    bundle: &Path,
    archive: &[u8],
    rename: impl FnMut(&Path, &Path) -> io::Result<()>,
) -> UpdateResult<()> {
    let parent = bundle.parent().ok_or_else(|| {
        UpdateError::Install(format!("{} has no parent directory", bundle.display()))
    })?;
    // Staging next to the bundle keeps every rename on one filesystem.
    let staging = private_tempdir_in(parent).map_err(|e| io_at(e, parent, PERMISSION_HINT))?;
    let extracted = staging.path().join("new");
    unpack_tar_gz(archive, &extracted)?;
    let replacement = find_bundle(&extracted)?;
    let backup = staging.path().join("old.app");

    match swap(bundle, &replacement, &backup, rename) {
        Ok(()) => Ok(()),
        Err(SwapError::Untouched(err)) => Err(io_at(err, bundle, PERMISSION_HINT)),
        Err(SwapError::Stranded { err, restore }) => {
            // Dropping `staging` would delete the only copy of the old app.
            let kept = staging.keep();
            Err(UpdateError::Install(format!(
                "could not install the new app ({err}) nor restore the previous one ({restore}); \
                 the previous app is at {}",
                kept.join("old.app").display()
            )))
        }
    }
}

fn unpack_tar_gz(archive: &[u8], dest: &Path) -> UpdateResult<()> {
    fs::create_dir(dest)?;
    tar::Archive::new(GzDecoder::new(archive))
        .unpack(dest)
        .map_err(|e| UpdateError::Install(format!("could not extract the update archive: {e}")))
}

/// The archive must hold exactly one top-level `.app` with a
/// `Contents/MacOS` dir; anything else is refused before the swap.
fn find_bundle(dir: &Path) -> UpdateResult<PathBuf> {
    let mut bundles = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() && path.extension().is_some_and(|ext| ext == "app") {
            bundles.push(path);
        }
    }
    match bundles.as_slice() {
        [only] if only.join("Contents").join("MacOS").is_dir() => Ok(only.clone()),
        _ => Err(UpdateError::Install(
            "the update archive does not contain exactly one .app bundle".to_string(),
        )),
    }
}

#[derive(Debug)]
enum SwapError {
    /// Nothing changed on disk (or the old bundle was put back).
    Untouched(io::Error),
    /// The old bundle sits at the backup path and could not be moved back.
    Stranded { err: io::Error, restore: io::Error },
}

fn swap(
    current: &Path,
    replacement: &Path,
    backup: &Path,
    mut rename: impl FnMut(&Path, &Path) -> io::Result<()>,
) -> Result<(), SwapError> {
    rename(current, backup).map_err(SwapError::Untouched)?;
    if let Err(err) = rename(replacement, current) {
        return match rename(backup, current) {
            Ok(()) => Err(SwapError::Untouched(err)),
            Err(restore) => Err(SwapError::Stranded { err, restore }),
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::test_support::{fake_bundle, tar_gz};

    fn staging_leftovers(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(".httui-update-"))
            .collect()
    }

    #[test]
    fn replaces_the_bundle_and_cleans_up() {
        let root = tempfile::tempdir().unwrap();
        let bundle = fake_bundle(root.path(), "httui.app", "old");
        fs::write(bundle.join("Contents/Resources-only-in-old"), "x").unwrap();
        let archive = tar_gz(&[("httui.app/Contents/MacOS/httui-tui", b"new")]);

        install_bundle(&bundle, &archive).unwrap();

        let tui = fs::read_to_string(bundle.join("Contents/MacOS/httui-tui")).unwrap();
        assert_eq!(tui, "new");
        assert!(!bundle.join("Contents/Resources-only-in-old").exists());
        assert!(staging_leftovers(root.path()).is_empty());
    }

    #[test]
    fn keeps_the_install_path_even_if_the_archive_names_it_differently() {
        let root = tempfile::tempdir().unwrap();
        let bundle = fake_bundle(root.path(), "httui-beta.app", "old");
        let archive = tar_gz(&[("httui.app/Contents/MacOS/httui-tui", b"new")]);
        install_bundle(&bundle, &archive).unwrap();
        assert_eq!(
            fs::read_to_string(bundle.join("Contents/MacOS/httui-tui")).unwrap(),
            "new"
        );
        assert!(!root.path().join("httui.app").exists());
    }

    #[test]
    fn refuses_archives_without_exactly_one_bundle() {
        let root = tempfile::tempdir().unwrap();
        let bundle = fake_bundle(root.path(), "httui.app", "old");
        let archives = [
            tar_gz(&[("readme.txt", b"x")]),
            tar_gz(&[
                ("a.app/Contents/MacOS/x", b"1"),
                ("b.app/Contents/MacOS/x", b"2"),
            ]),
            tar_gz(&[("httui.app/Contents/Info.plist", b"no MacOS dir")]),
        ];
        for archive in archives {
            let err = install_bundle(&bundle, &archive).unwrap_err();
            assert!(err.to_string().contains("exactly one .app"), "{err}");
            assert_eq!(
                fs::read_to_string(bundle.join("Contents/MacOS/httui-tui")).unwrap(),
                "old"
            );
            assert!(staging_leftovers(root.path()).is_empty());
        }
    }

    #[test]
    fn corrupt_archive_leaves_the_install_untouched() {
        let root = tempfile::tempdir().unwrap();
        let bundle = fake_bundle(root.path(), "httui.app", "old");
        let err = install_bundle(&bundle, b"definitely not gzip").unwrap_err();
        assert!(err.to_string().contains("could not extract"), "{err}");
        assert!(bundle.join("Contents/MacOS/httui-tui").exists());
    }

    #[test]
    fn bundle_without_parent_is_rejected() {
        let err = install_bundle(Path::new("/"), b"").unwrap_err();
        assert!(err.to_string().contains("no parent directory"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn unwritable_parent_reports_a_permission_hint() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let apps = root.path().join("Applications");
        fs::create_dir(&apps).unwrap();
        let bundle = fake_bundle(&apps, "httui.app", "old");
        fs::set_permissions(&apps, fs::Permissions::from_mode(0o555)).unwrap();
        let writable_anyway = fs::write(apps.join("probe"), "").is_ok();

        let result = install_bundle(&bundle, &tar_gz(&[("httui.app/Contents/MacOS/x", b"")]));
        fs::set_permissions(&apps, fs::Permissions::from_mode(0o755)).unwrap();
        if writable_anyway {
            return; // running as root: permissions are not enforced
        }
        let err = result.unwrap_err();
        assert!(matches!(err, UpdateError::PermissionDenied { .. }), "{err}");
        assert!(err.to_string().contains("App Management"), "{err}");
    }

    /// Real renames except the ones whose 1-based index is in `fail`.
    fn failing_rename(fail: &'static [usize]) -> impl FnMut(&Path, &Path) -> io::Result<()> {
        let mut calls = 0;
        move |from, to| {
            calls += 1;
            if fail.contains(&calls) {
                Err(io::Error::from(io::ErrorKind::PermissionDenied))
            } else {
                fs::rename(from, to)
            }
        }
    }

    #[test]
    fn failed_move_in_restores_and_reports_permissions() {
        let root = tempfile::tempdir().unwrap();
        let bundle = fake_bundle(root.path(), "httui.app", "old");
        let archive = tar_gz(&[("httui.app/Contents/MacOS/httui-tui", b"new")]);
        let err = install_bundle_with(&bundle, &archive, failing_rename(&[2])).unwrap_err();
        assert!(matches!(err, UpdateError::PermissionDenied { .. }), "{err}");
        assert_eq!(
            fs::read_to_string(bundle.join("Contents/MacOS/httui-tui")).unwrap(),
            "old"
        );
        assert!(staging_leftovers(root.path()).is_empty());
    }

    #[test]
    fn stranded_backup_is_kept_and_its_path_reported() {
        let root = tempfile::tempdir().unwrap();
        let bundle = fake_bundle(root.path(), "httui.app", "old");
        let archive = tar_gz(&[("httui.app/Contents/MacOS/httui-tui", b"new")]);
        let err = install_bundle_with(&bundle, &archive, failing_rename(&[2, 3])).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("previous app is at"), "{text}");
        let leftovers = staging_leftovers(root.path());
        assert_eq!(leftovers.len(), 1, "{leftovers:?}");
        let backup = root.path().join(&leftovers[0]).join("old.app");
        assert!(text.contains(&backup.display().to_string()), "{text}");
        assert_eq!(
            fs::read_to_string(backup.join("Contents/MacOS/httui-tui")).unwrap(),
            "old"
        );
    }

    #[test]
    fn swap_moves_old_aside_and_new_in() {
        let root = tempfile::tempdir().unwrap();
        let current = fake_bundle(root.path(), "httui.app", "old");
        let replacement = fake_bundle(&root.path().join("stage"), "httui.app", "new");
        let backup = root.path().join("old.app");
        swap(&current, &replacement, &backup, |a, b| fs::rename(a, b)).unwrap();
        assert_eq!(
            fs::read_to_string(current.join("Contents/MacOS/httui-tui")).unwrap(),
            "new"
        );
        assert!(backup.join("Contents/MacOS/httui-tui").exists());
    }

    #[test]
    fn swap_restores_the_old_bundle_when_the_new_one_cannot_move_in() {
        let root = tempfile::tempdir().unwrap();
        let current = fake_bundle(root.path(), "httui.app", "old");
        let missing = root.path().join("missing.app");
        let backup = root.path().join("old.app");
        let err = swap(&current, &missing, &backup, |a, b| fs::rename(a, b)).unwrap_err();
        assert!(matches!(err, SwapError::Untouched(_)), "{err:?}");
        assert_eq!(
            fs::read_to_string(current.join("Contents/MacOS/httui-tui")).unwrap(),
            "old"
        );
        assert!(!backup.exists());
    }

    #[test]
    fn swap_reports_untouched_when_the_first_rename_fails() {
        let root = tempfile::tempdir().unwrap();
        let err = swap(
            &root.path().join("absent.app"),
            &root.path().join("new.app"),
            &root.path().join("old.app"),
            |a, b| fs::rename(a, b),
        )
        .unwrap_err();
        assert!(matches!(err, SwapError::Untouched(_)));
    }

    #[test]
    fn swap_reports_stranded_when_restore_fails() {
        let mut calls = 0;
        let err = swap(
            Path::new("/a.app"),
            Path::new("/b.app"),
            Path::new("/c.app"),
            |_, _| {
                calls += 1;
                if calls == 1 {
                    Ok(())
                } else {
                    Err(io::Error::other(format!("rename {calls} failed")))
                }
            },
        )
        .unwrap_err();
        match err {
            SwapError::Stranded { err, restore } => {
                assert_eq!(err.to_string(), "rename 2 failed");
                assert_eq!(restore.to_string(), "rename 3 failed");
            }
            other => panic!("expected stranded, got {other:?}"),
        }
    }
}
