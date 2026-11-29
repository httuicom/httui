use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageKind {
    Deb,
    Rpm,
}

impl PackageKind {
    /// Suffix of both the manifest platform key and the package file.
    pub fn suffix(self) -> &'static str {
        match self {
            PackageKind::Deb => "deb",
            PackageKind::Rpm => "rpm",
        }
    }
}

/// How the running binary was installed — decides which release asset
/// to fetch and how to put it in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallLayout {
    /// `…/X.app/Contents/MacOS/<bin>`; `bundle` is the `X.app` dir.
    MacBundle { bundle: PathBuf },
    /// The AppImage file the binary was started from.
    AppImage { file: PathBuf },
    /// A `.deb` / `.rpm` install under `/usr`.
    SystemPackage(PackageKind),
}

/// Snapshot of the process facts layout detection depends on, so tests
/// can describe any install without touching the real environment.
#[derive(Debug, Clone)]
pub struct InstallEnv {
    /// Canonical path of the running executable (symlinks resolved).
    pub exe: PathBuf,
    pub os: String,
    pub arch: String,
    pub appimage: Option<PathBuf>,
    pub appdir: Option<PathBuf>,
    pub path_var: Option<OsString>,
}

impl InstallEnv {
    pub fn from_process() -> std::io::Result<Self> {
        let exe = std::env::current_exe()?;
        // Installs are usually reached through a symlink such as
        // ~/.local/bin/httui -> /Applications/httui.app/Contents/MacOS/httui.
        let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
        Ok(Self {
            exe,
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            appimage: std::env::var_os("APPIMAGE").map(PathBuf::from),
            appdir: std::env::var_os("APPDIR").map(PathBuf::from),
            path_var: std::env::var_os("PATH"),
        })
    }

    pub fn has_command(&self, name: &str) -> bool {
        find_in_path(name, self.path_var.as_deref()).is_some()
    }
}

/// `None` means self-update is not supported for this install (Windows,
/// cargo builds, `cargo install`, unknown locations).
pub fn detect_layout(
    env: &InstallEnv,
    has_command: impl Fn(&str) -> bool,
) -> Option<InstallLayout> {
    if is_cargo_build_path(&env.exe) {
        return None;
    }
    match env.os.as_str() {
        "macos" => mac_bundle_root(&env.exe).map(|bundle| InstallLayout::MacBundle { bundle }),
        "linux" => linux_layout(env, has_command),
        _ => None,
    }
}

fn linux_layout(env: &InstallEnv, has_command: impl Fn(&str) -> bool) -> Option<InstallLayout> {
    // APPIMAGE is inherited by every child of an AppImage-packaged app
    // (terminal emulators included), so it only identifies *our* AppImage
    // when this binary runs from inside that image's mount (APPDIR).
    if let (Some(file), Some(appdir)) = (&env.appimage, &env.appdir) {
        if env.exe.starts_with(appdir) {
            return Some(InstallLayout::AppImage { file: file.clone() });
        }
    }
    if !is_system_package_path(&env.exe) {
        return None;
    }
    if has_command("dpkg") {
        Some(InstallLayout::SystemPackage(PackageKind::Deb))
    } else if has_command("rpm") {
        Some(InstallLayout::SystemPackage(PackageKind::Rpm))
    } else {
        None
    }
}

/// `/Applications/httui.app/Contents/MacOS/httui-tui` → `/Applications/httui.app`.
pub fn mac_bundle_root(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let is_bundle = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension().is_some_and(|ext| ext == "app");
    is_bundle.then(|| bundle.to_path_buf())
}

/// Package managers own `/usr`; `/usr/local` is for hand-installed
/// software and must not be overwritten by a package.
fn is_system_package_path(exe: &Path) -> bool {
    exe.starts_with("/usr") && !exe.starts_with("/usr/local")
}

/// `…/target/{debug,release}/…` or `…/target/<triple>/{debug,release}/…`.
fn is_cargo_build_path(exe: &Path) -> bool {
    let parts: Vec<&OsStr> = exe
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s),
            _ => None,
        })
        .collect();
    parts.iter().enumerate().any(|(i, part)| {
        *part == "target"
            && parts[i + 1..]
                .iter()
                .take(2)
                .any(|p| *p == "debug" || *p == "release")
    })
}

/// Manifest keys to try for `layout`, most specific first. The bare
/// `<os>-<arch>` alias points at the `.app` / AppImage asset, so it is
/// only a fallback for those two layouts.
pub fn platform_keys(layout: &InstallLayout, arch: &str) -> Vec<String> {
    let arch = tauri_arch(arch);
    match layout {
        InstallLayout::MacBundle { .. } => {
            vec![format!("darwin-{arch}-app"), format!("darwin-{arch}")]
        }
        InstallLayout::AppImage { .. } => {
            vec![format!("linux-{arch}-appimage"), format!("linux-{arch}")]
        }
        InstallLayout::SystemPackage(kind) => vec![format!("linux-{arch}-{}", kind.suffix())],
    }
}

/// `std::env::consts::ARCH` → the arch names Tauri writes in manifests.
fn tauri_arch(arch: &str) -> &str {
    match arch {
        "x86" => "i686",
        "arm" => "armv7",
        other => other,
    }
}

pub fn find_in_path(name: &str, path_var: Option<&OsStr>) -> Option<PathBuf> {
    std::env::split_paths(path_var?)
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable(candidate))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(os: &str, exe: &str) -> InstallEnv {
        InstallEnv {
            exe: PathBuf::from(exe),
            os: os.to_string(),
            arch: "aarch64".to_string(),
            appimage: None,
            appdir: None,
            path_var: None,
        }
    }

    fn none(_: &str) -> bool {
        false
    }

    #[test]
    fn detects_macos_bundle() {
        let e = env("macos", "/Applications/httui.app/Contents/MacOS/httui-tui");
        assert_eq!(
            detect_layout(&e, none),
            Some(InstallLayout::MacBundle {
                bundle: PathBuf::from("/Applications/httui.app")
            })
        );
    }

    #[test]
    fn macos_outside_a_bundle_is_unsupported() {
        for exe in [
            "/Users/me/.cargo/bin/httui-tui",
            "/Applications/httui/Contents/MacOS/httui-tui",
            "/Applications/httui.app/Contents/Resources/httui-tui",
            "/Applications/httui.app/Other/MacOS/httui-tui",
            "/httui-tui",
        ] {
            assert_eq!(detect_layout(&env("macos", exe), none), None, "{exe}");
        }
    }

    #[test]
    fn cargo_build_outputs_are_unsupported() {
        for exe in [
            "/src/httui/target/debug/httui-tui",
            "/src/httui/target/aarch64-apple-darwin/release/httui-tui",
            "/src/httui/target/release/bundle/macos/httui.app/Contents/MacOS/httui-tui",
            "/usr/src/httui/target/debug/httui-tui",
        ] {
            assert_eq!(detect_layout(&env("macos", exe), |_| true), None, "{exe}");
            assert_eq!(detect_layout(&env("linux", exe), |_| true), None, "{exe}");
        }
        let near_miss = env(
            "macos",
            "/Volumes/target/x/y/httui.app/Contents/MacOS/httui-tui",
        );
        assert!(detect_layout(&near_miss, none).is_some());
    }

    #[test]
    fn appimage_requires_running_from_its_mount() {
        let mut e = env("linux", "/tmp/.mount_httuiAb12/usr/bin/httui-tui");
        e.appimage = Some(PathBuf::from("/home/me/Apps/httui.AppImage"));
        e.appdir = Some(PathBuf::from("/tmp/.mount_httuiAb12"));
        assert_eq!(
            detect_layout(&e, |_| true),
            Some(InstallLayout::AppImage {
                file: PathBuf::from("/home/me/Apps/httui.AppImage")
            })
        );

        // Inherited from another AppImage (e.g. the terminal emulator).
        e.appdir = Some(PathBuf::from("/tmp/.mount_wezterm99"));
        assert_eq!(detect_layout(&e, |_| true), None);
        e.appdir = None;
        assert_eq!(detect_layout(&e, |_| true), None);
    }

    #[test]
    fn system_package_prefers_dpkg_then_rpm() {
        let e = env("linux", "/usr/bin/httui-tui");
        assert_eq!(
            detect_layout(&e, |c| c == "dpkg" || c == "rpm"),
            Some(InstallLayout::SystemPackage(PackageKind::Deb))
        );
        assert_eq!(
            detect_layout(&e, |c| c == "rpm"),
            Some(InstallLayout::SystemPackage(PackageKind::Rpm))
        );
        assert_eq!(detect_layout(&e, none), None);
    }

    #[test]
    fn linux_paths_outside_usr_are_unsupported() {
        for exe in [
            "/usr/local/bin/httui-tui",
            "/home/me/.cargo/bin/httui-tui",
            "/opt/httui/httui-tui",
            "/usrx/bin/httui-tui",
        ] {
            assert_eq!(detect_layout(&env("linux", exe), |_| true), None, "{exe}");
        }
    }

    #[test]
    fn other_operating_systems_are_unsupported() {
        let e = env("windows", "C:/Program Files/httui/httui-tui.exe");
        assert_eq!(detect_layout(&e, |_| true), None);
    }

    #[test]
    fn platform_keys_follow_tauri_naming() {
        let mac = InstallLayout::MacBundle {
            bundle: PathBuf::from("/A/httui.app"),
        };
        assert_eq!(
            platform_keys(&mac, "aarch64"),
            ["darwin-aarch64-app", "darwin-aarch64"]
        );
        assert_eq!(platform_keys(&mac, "x86_64")[0], "darwin-x86_64-app");
        let image = InstallLayout::AppImage {
            file: PathBuf::from("/a.AppImage"),
        };
        assert_eq!(
            platform_keys(&image, "x86_64"),
            ["linux-x86_64-appimage", "linux-x86_64"]
        );
        assert_eq!(
            platform_keys(&InstallLayout::SystemPackage(PackageKind::Deb), "x86_64"),
            ["linux-x86_64-deb"]
        );
        assert_eq!(
            platform_keys(&InstallLayout::SystemPackage(PackageKind::Rpm), "x86"),
            ["linux-i686-rpm"]
        );
        assert_eq!(
            platform_keys(&InstallLayout::SystemPackage(PackageKind::Rpm), "arm"),
            ["linux-armv7-rpm"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn find_in_path_requires_an_executable_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let exec = dir.path().join("dpkg");
        std::fs::write(&exec, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&exec, std::fs::Permissions::from_mode(0o755)).unwrap();
        let plain = dir.path().join("rpm");
        std::fs::write(&plain, "").unwrap();
        std::fs::create_dir(dir.path().join("sudo")).unwrap();

        let path = std::env::join_paths([Path::new("/nonexistent"), dir.path()]).unwrap();
        assert_eq!(find_in_path("dpkg", Some(&path)), Some(exec));
        assert_eq!(find_in_path("rpm", Some(&path)), None);
        assert_eq!(find_in_path("sudo", Some(&path)), None);
        assert_eq!(find_in_path("dpkg", None), None);

        let mut e = env("linux", "/usr/bin/httui-tui");
        e.path_var = Some(path);
        assert!(e.has_command("dpkg"));
        assert!(!e.has_command("rpm"));
    }

    #[test]
    fn from_process_resolves_the_running_binary() {
        let e = InstallEnv::from_process().unwrap();
        assert!(e.exe.is_absolute());
        assert!(e.exe.exists());
        assert_eq!(e.os, std::env::consts::OS);
        assert_eq!(e.arch, std::env::consts::ARCH);
        // The test binary lives in cargo's target dir.
        assert_eq!(detect_layout(&e, |_| true), None);
    }
}
