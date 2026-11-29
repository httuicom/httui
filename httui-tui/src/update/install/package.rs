use std::ffi::OsString;
use std::io::{self, Write};
use std::path::Path;
use std::process::Command;

use super::private_tempdir_in;
use crate::update::error::{UpdateError, UpdateResult};
use crate::update::layout::PackageKind;

/// Runs an external program with inherited stdio and returns its exit
/// code (`None` when killed by a signal).
pub trait CommandRunner {
    fn run(&mut self, program: &str, args: &[OsString]) -> io::Result<Option<i32>>;
}

pub struct SystemRunner;

impl CommandRunner for SystemRunner {
    fn run(&mut self, program: &str, args: &[OsString]) -> io::Result<Option<i32>> {
        Command::new(program).args(args).status().map(|s| s.code())
    }
}

/// `sudo dpkg -i <file>` / `sudo rpm -U <file>`, without `sudo` when
/// it is unavailable.
pub fn package_command(kind: PackageKind, file: &Path, use_sudo: bool) -> (String, Vec<OsString>) {
    let (tool, flag) = match kind {
        PackageKind::Deb => ("dpkg", "-i"),
        PackageKind::Rpm => ("rpm", "-U"),
    };
    let mut args: Vec<OsString> = vec![flag.into(), file.into()];
    if use_sudo {
        args.insert(0, tool.into());
        ("sudo".to_string(), args)
    } else {
        (tool.to_string(), args)
    }
}

/// Writes the verified package to a private temp dir and hands it to
/// the system package manager.
pub fn install_package(
    kind: PackageKind,
    package: &[u8],
    use_sudo: bool,
    runner: &mut dyn CommandRunner,
    out: &mut dyn Write,
) -> UpdateResult<()> {
    let dir = private_tempdir_in(&std::env::temp_dir())?;
    let file = dir.path().join(format!("httui-update.{}", kind.suffix()));
    std::fs::write(&file, package)?;

    let (program, args) = package_command(kind, &file, use_sudo);
    let shown = render_command(&program, &args);
    writeln!(out, "Running: {shown}")?;
    match runner.run(&program, &args)? {
        Some(0) => Ok(()),
        code => Err(UpdateError::PackageManager {
            command: shown,
            code: code.unwrap_or(-1),
        }),
    }
}

fn render_command(program: &str, args: &[OsString]) -> String {
    std::iter::once(program.to_string())
        .chain(args.iter().map(|a| a.to_string_lossy().into_owned()))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Records each call and snapshots the package file it was handed.
    struct FakeRunner {
        code: Option<i32>,
        calls: Vec<(String, Vec<OsString>, Vec<u8>)>,
    }

    impl CommandRunner for FakeRunner {
        fn run(&mut self, program: &str, args: &[OsString]) -> io::Result<Option<i32>> {
            let file = std::fs::read(args.last().unwrap()).unwrap();
            self.calls.push((program.to_string(), args.to_vec(), file));
            Ok(self.code)
        }
    }

    fn os(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn command_shapes() {
        let file = Path::new("/tmp/x/httui-update.deb");
        assert_eq!(
            package_command(PackageKind::Deb, file, true),
            (
                "sudo".to_string(),
                os(&["dpkg", "-i", "/tmp/x/httui-update.deb"])
            )
        );
        assert_eq!(
            package_command(PackageKind::Rpm, Path::new("/t/p.rpm"), false),
            ("rpm".to_string(), os(&["-U", "/t/p.rpm"]))
        );
    }

    #[test]
    fn hands_the_verified_file_to_the_package_manager() {
        let mut runner = FakeRunner {
            code: Some(0),
            calls: vec![],
        };
        let mut out = Vec::new();
        install_package(PackageKind::Deb, b"deb bytes", true, &mut runner, &mut out).unwrap();

        let (program, args, file) = &runner.calls[0];
        assert_eq!(program, "sudo");
        assert_eq!(&args[..2], os(&["dpkg", "-i"]).as_slice());
        assert_eq!(file, b"deb bytes");
        let path = PathBuf::from(&args[2]);
        assert_eq!(path.extension().unwrap(), "deb");
        assert!(!path.exists(), "temp package should be cleaned up");
        let printed = String::from_utf8(out).unwrap();
        assert!(printed.starts_with("Running: sudo dpkg -i "), "{printed}");
    }

    #[test]
    fn failing_package_manager_is_an_error() {
        for (code, expected) in [(Some(1), 1), (None, -1)] {
            let mut runner = FakeRunner {
                code,
                calls: vec![],
            };
            let err = install_package(
                PackageKind::Rpm,
                b"rpm",
                false,
                &mut runner,
                &mut Vec::new(),
            )
            .unwrap_err();
            match err {
                UpdateError::PackageManager { command, code } => {
                    assert!(command.starts_with("rpm -U "), "{command}");
                    assert_eq!(code, expected);
                }
                other => panic!("unexpected {other}"),
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn system_runner_reports_exit_codes() {
        let mut runner = SystemRunner;
        assert_eq!(runner.run("sh", &os(&["-c", "exit 0"])).unwrap(), Some(0));
        assert_eq!(runner.run("sh", &os(&["-c", "exit 3"])).unwrap(), Some(3));
        assert!(runner.run("/nonexistent/httui-no-such-tool", &[]).is_err());
    }
}
