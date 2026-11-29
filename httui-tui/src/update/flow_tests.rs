use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use super::*;
use crate::update::test_support::{fake_bundle, tar_gz, FakeFetcher, SigningKey};

const MANIFEST_URL: &str = "https://example.test/latest.json";
const MAC_URL: &str = "https://example.test/v9.9.9/httui_aarch64.app.tar.gz";
const IMAGE_URL: &str = "https://example.test/v9.9.9/httui_9.9.9_amd64.AppImage";
const DEB_URL: &str = "https://example.test/v9.9.9/httui_9.9.9_amd64.deb";
const RPM_URL: &str = "https://example.test/v9.9.9/httui-9.9.9-1.x86_64.rpm";

#[derive(Default)]
struct RecordingRunner {
    calls: Vec<(String, Vec<OsString>)>,
}

impl CommandRunner for RecordingRunner {
    fn run(&mut self, program: &str, args: &[OsString]) -> io::Result<Option<i32>> {
        self.calls.push((program.to_string(), args.to_vec()));
        Ok(Some(0))
    }
}

fn manifest(version: &str, assets: &[(&str, &str, &str)]) -> String {
    let platforms: serde_json::Map<String, serde_json::Value> = assets
        .iter()
        .map(|(key, url, sig)| {
            (
                key.to_string(),
                serde_json::json!({ "url": url, "signature": sig }),
            )
        })
        .collect();
    serde_json::json!({ "version": version, "notes": "n", "platforms": platforms }).to_string()
}

fn env(os: &str, exe: &Path) -> InstallEnv {
    InstallEnv {
        exe: exe.to_path_buf(),
        os: os.to_string(),
        arch: if os == "macos" { "aarch64" } else { "x86_64" }.to_string(),
        appimage: None,
        appdir: None,
        path_var: None,
    }
}

struct Run {
    result: UpdateResult<Outcome>,
    output: String,
    requested: Vec<String>,
    runner: RecordingRunner,
}

async fn run(fetcher: FakeFetcher, env: &InstallEnv, key: &SigningKey, request: Request) -> Run {
    let mut runner = RecordingRunner::default();
    let pubkey = key.pubkey_b64();
    let mut out = Vec::new();
    let result = Updater {
        fetcher: &fetcher,
        runner: &mut runner,
        env,
        current: Version::new(0, 4, 7),
        pubkey: &pubkey,
        manifest_url: MANIFEST_URL,
    }
    .run(request, &mut out)
    .await;
    Run {
        result,
        output: String::from_utf8(out).unwrap(),
        requested: fetcher.requested.take(),
        runner,
    }
}

fn install() -> Request {
    Request::default()
}

fn mac_install(root: &Path) -> (PathBuf, InstallEnv) {
    let bundle = fake_bundle(&root.join("Applications"), "httui.app", "old");
    let env = env("macos", &bundle.join("Contents/MacOS/httui-tui"));
    (bundle, env)
}

fn tui_of(bundle: &Path) -> String {
    std::fs::read_to_string(bundle.join("Contents/MacOS/httui-tui")).unwrap()
}

#[tokio::test]
async fn check_reports_an_available_update_without_downloading() {
    let key = SigningKey::generate();
    let fetcher = FakeFetcher::default().with(MANIFEST_URL, manifest("9.9.9", &[]));
    let run = run(
        fetcher,
        &env("linux", Path::new("/usr/bin/httui-tui")),
        &key,
        Request {
            check_only: true,
            force: false,
        },
    )
    .await;
    assert_eq!(run.result.unwrap(), Outcome::Checked);
    assert!(
        run.output
            .contains("httui 9.9.9 is available (installed: 0.4.7)"),
        "{}",
        run.output
    );
    assert_eq!(run.requested, [MANIFEST_URL]);
}

#[tokio::test]
async fn check_reports_up_to_date() {
    let key = SigningKey::generate();
    let fetcher = FakeFetcher::default().with(MANIFEST_URL, manifest("v0.4.6", &[]));
    let run = run(
        fetcher,
        &env("macos", Path::new("/x")),
        &key,
        Request {
            check_only: true,
            force: true,
        },
    )
    .await;
    assert_eq!(run.result.unwrap(), Outcome::Checked);
    assert!(run
        .output
        .contains("httui 0.4.7 is up to date (latest release: 0.4.6)"));
}

#[tokio::test]
async fn up_to_date_install_downloads_nothing() {
    let key = SigningKey::generate();
    let root = tempfile::tempdir().unwrap();
    let (bundle, env) = mac_install(root.path());
    let fetcher = FakeFetcher::default().with(MANIFEST_URL, manifest("0.4.7", &[]));
    let run = run(fetcher, &env, &key, install()).await;
    assert_eq!(run.result.unwrap(), Outcome::UpToDate);
    assert_eq!(run.requested, [MANIFEST_URL]);
    assert_eq!(tui_of(&bundle), "old");
}

#[tokio::test]
async fn unsupported_install_stops_before_downloading() {
    let key = SigningKey::generate();
    let fetcher = FakeFetcher::default().with(MANIFEST_URL, manifest("9.9.9", &[]));
    let exe = Path::new("/home/me/.cargo/bin/httui-tui");
    let run = run(fetcher, &env("linux", exe), &key, install()).await;
    assert_eq!(run.result.unwrap(), Outcome::Unsupported);
    assert_eq!(run.requested, [MANIFEST_URL]);
}

#[tokio::test]
async fn mac_bundle_is_downloaded_verified_and_swapped() {
    let key = SigningKey::generate();
    let root = tempfile::tempdir().unwrap();
    let (bundle, env) = mac_install(root.path());
    let archive = tar_gz(&[("httui.app/Contents/MacOS/httui-tui", b"new")]);
    let fetcher = FakeFetcher::default()
        .with(
            MANIFEST_URL,
            manifest(
                "9.9.9",
                &[
                    ("darwin-x86_64-app", "https://wrong.test/x64", "nope"),
                    ("darwin-aarch64-app", MAC_URL, &key.sign(&archive)),
                ],
            ),
        )
        .with(MAC_URL, archive);

    let run = run(fetcher, &env, &key, install()).await;

    assert_eq!(
        run.result.unwrap(),
        Outcome::Installed(Version::new(9, 9, 9))
    );
    assert_eq!(tui_of(&bundle), "new");
    assert_eq!(run.requested, [MANIFEST_URL, MAC_URL]);
    let expected = [
        "Checking for updates...",
        "Downloading httui_aarch64.app.tar.gz (0.0 MB)...",
        "Verifying signature...",
        &format!("Installing into {}...", bundle.display()),
        "Updated httui 0.4.7 -> 9.9.9. Restart httui to use the new version.",
    ];
    assert_eq!(run.output.lines().collect::<Vec<_>>(), expected);
}

#[tokio::test]
async fn force_reinstalls_the_current_release() {
    let key = SigningKey::generate();
    let root = tempfile::tempdir().unwrap();
    let (bundle, env) = mac_install(root.path());
    let archive = tar_gz(&[("httui.app/Contents/MacOS/httui-tui", b"same")]);
    let fetcher = FakeFetcher::default()
        .with(
            MANIFEST_URL,
            manifest("0.4.7", &[("darwin-aarch64", MAC_URL, &key.sign(&archive))]),
        )
        .with(MAC_URL, archive);
    let request = Request {
        check_only: false,
        force: true,
    };
    let run = run(fetcher, &env, &key, request).await;
    assert_eq!(
        run.result.unwrap(),
        Outcome::Installed(Version::new(0, 4, 7))
    );
    assert_eq!(tui_of(&bundle), "same");
}

#[tokio::test]
async fn bad_signature_installs_nothing() {
    let key = SigningKey::generate();
    let attacker = SigningKey::generate();
    let root = tempfile::tempdir().unwrap();
    let (bundle, env) = mac_install(root.path());
    let archive = tar_gz(&[("httui.app/Contents/MacOS/httui-tui", b"evil")]);
    let fetcher = FakeFetcher::default()
        .with(
            MANIFEST_URL,
            manifest(
                "9.9.9",
                &[("darwin-aarch64-app", MAC_URL, &attacker.sign(&archive))],
            ),
        )
        .with(MAC_URL, archive);

    let run = run(fetcher, &env, &key, install()).await;

    let err = run.result.unwrap_err();
    assert!(matches!(err, UpdateError::Signature(_)), "{err}");
    assert_eq!(tui_of(&bundle), "old");
    assert!(!run.output.contains("Installing"), "{}", run.output);
}

#[tokio::test]
async fn release_without_a_matching_asset_is_an_error() {
    let key = SigningKey::generate();
    let root = tempfile::tempdir().unwrap();
    let (_, env) = mac_install(root.path());
    let fetcher = FakeFetcher::default().with(
        MANIFEST_URL,
        manifest("9.9.9", &[("linux-x86_64-deb", DEB_URL, "s")]),
    );
    let err = run(fetcher, &env, &key, install())
        .await
        .result
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "the latest release has no download for darwin-aarch64-app / darwin-aarch64"
    );
}

#[tokio::test]
async fn appimage_is_replaced_in_place() {
    let key = SigningKey::generate();
    let root = tempfile::tempdir().unwrap();
    let image = root.path().join("httui.AppImage");
    std::fs::write(&image, "old").unwrap();
    let mount = root.path().join(".mount_httui");
    let mut env = env("linux", &mount.join("usr/bin/httui-tui"));
    env.appimage = Some(image.clone());
    env.appdir = Some(mount);
    let fetcher = FakeFetcher::default()
        .with(
            MANIFEST_URL,
            manifest(
                "9.9.9",
                &[("linux-x86_64-appimage", IMAGE_URL, &key.sign(b"new image"))],
            ),
        )
        .with(IMAGE_URL, b"new image".to_vec());

    let run = run(fetcher, &env, &key, install()).await;

    assert_eq!(
        run.result.unwrap(),
        Outcome::Installed(Version::new(9, 9, 9))
    );
    assert_eq!(std::fs::read(&image).unwrap(), b"new image");
    assert!(run.runner.calls.is_empty());
}

#[cfg(unix)]
fn path_with(dir: &Path, tools: &[&str]) -> OsString {
    use std::os::unix::fs::PermissionsExt;
    for tool in tools {
        let path = dir.join(tool);
        std::fs::write(&path, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    dir.as_os_str().to_os_string()
}

#[cfg(unix)]
#[tokio::test]
async fn deb_install_goes_through_sudo_dpkg() {
    let key = SigningKey::generate();
    let tools = tempfile::tempdir().unwrap();
    let mut env = env("linux", Path::new("/usr/bin/httui-tui"));
    env.path_var = Some(path_with(tools.path(), &["dpkg", "rpm", "sudo"]));
    let fetcher = FakeFetcher::default()
        .with(
            MANIFEST_URL,
            manifest(
                "9.9.9",
                &[
                    ("linux-x86_64-deb", DEB_URL, &key.sign(b"deb")),
                    ("linux-x86_64-rpm", RPM_URL, &key.sign(b"rpm")),
                ],
            ),
        )
        .with(DEB_URL, b"deb".to_vec());

    let run = run(fetcher, &env, &key, install()).await;

    assert_eq!(
        run.result.unwrap(),
        Outcome::Installed(Version::new(9, 9, 9))
    );
    let (program, args) = &run.runner.calls[0];
    assert_eq!(program, "sudo");
    assert_eq!(args[0], "dpkg");
    assert_eq!(args[1], "-i");
    assert!(run.output.contains("Installing the deb package..."));
    assert!(run.output.contains("Running: sudo dpkg -i "));
}

#[cfg(unix)]
#[tokio::test]
async fn rpm_install_runs_without_sudo_when_missing() {
    let key = SigningKey::generate();
    let tools = tempfile::tempdir().unwrap();
    let mut env = env("linux", Path::new("/usr/bin/httui-tui"));
    env.path_var = Some(path_with(tools.path(), &["rpm"]));
    let fetcher = FakeFetcher::default()
        .with(
            MANIFEST_URL,
            manifest("9.9.9", &[("linux-x86_64-rpm", RPM_URL, &key.sign(b"rpm"))]),
        )
        .with(RPM_URL, b"rpm".to_vec());

    let run = run(fetcher, &env, &key, install()).await;

    assert_eq!(
        run.result.unwrap(),
        Outcome::Installed(Version::new(9, 9, 9))
    );
    let (program, args) = &run.runner.calls[0];
    assert_eq!(program, "rpm");
    assert_eq!(args[0], "-U");
    assert!(run.output.contains("Installing the rpm package..."));
}

#[tokio::test]
async fn manifest_failures_surface_as_errors() {
    let key = SigningKey::generate();
    let exe = Path::new("/usr/bin/httui-tui");

    let missing = run(FakeFetcher::default(), &env("linux", exe), &key, install()).await;
    let err = missing.result.unwrap_err();
    assert!(
        matches!(err, UpdateError::HttpStatus { status: 404, .. }),
        "{err}"
    );

    let fetcher = FakeFetcher::default().with(MANIFEST_URL, manifest("next", &[]));
    let bad_version = run(fetcher, &env("linux", exe), &key, install()).await;
    assert!(matches!(
        bad_version.result.unwrap_err(),
        UpdateError::Version { .. }
    ));
}

#[tokio::test]
async fn asset_download_failure_installs_nothing() {
    let key = SigningKey::generate();
    let root = tempfile::tempdir().unwrap();
    let (bundle, env) = mac_install(root.path());
    let fetcher = FakeFetcher::default().with(
        MANIFEST_URL,
        manifest("9.9.9", &[("darwin-aarch64-app", MAC_URL, "sig")]),
    );
    let err = run(fetcher, &env, &key, install())
        .await
        .result
        .unwrap_err();
    assert!(matches!(err, UpdateError::HttpStatus { .. }), "{err}");
    assert_eq!(tui_of(&bundle), "old");
}

#[tokio::test]
async fn unknown_download_size_still_announces_the_file() {
    let key = SigningKey::generate();
    let root = tempfile::tempdir().unwrap();
    let (_, env) = mac_install(root.path());
    let archive = tar_gz(&[("httui.app/Contents/MacOS/httui-tui", b"new")]);
    let fetcher = FakeFetcher::default()
        .with(
            MANIFEST_URL,
            manifest(
                "9.9.9",
                &[("darwin-aarch64-app", MAC_URL, &key.sign(&archive))],
            ),
        )
        .with(MAC_URL, archive)
        .without_length();
    let run = run(fetcher, &env, &key, install()).await;
    assert!(run.result.is_ok());
    assert!(
        run.output
            .contains("Downloading httui_aarch64.app.tar.gz...\n"),
        "{}",
        run.output
    );
}
