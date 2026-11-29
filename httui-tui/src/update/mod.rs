//! `httui-tui update`: self-update from the GitHub release manifest the
//! desktop updater also uses. Runs before any config, database or
//! terminal setup.

mod download;
mod error;
mod flow;
mod install;
mod layout;
mod manifest;
mod verify;

#[cfg(test)]
mod test_support;

use std::io::{self, Write};
use std::process::ExitCode;

use crate::cli::UpdateArgs;
use download::{Fetcher, HttpFetcher};
use error::UpdateResult;
use flow::{Outcome, Request, Updater};
use install::package::SystemRunner;
use layout::InstallEnv;
use manifest::{parse_version, MANIFEST_URL, RELEASES_URL};
use verify::UPDATER_PUBKEY;

pub async fn run(args: &UpdateArgs) -> ExitCode {
    let (mut out, mut err) = (io::stdout(), io::stderr());
    let code = match HttpFetcher::new() {
        Ok(fetcher) => run_with(args, &fetcher, MANIFEST_URL, &mut out, &mut err).await,
        Err(e) => report_error(&e, &mut err),
    };
    ExitCode::from(code)
}

/// Process exit code: 0 when checked, up to date or installed; 1 when
/// self-update is unsupported here or anything failed.
async fn run_with<F: Fetcher>(
    args: &UpdateArgs,
    fetcher: &F,
    manifest_url: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    match update(args, fetcher, manifest_url, out).await {
        Ok((Outcome::Unsupported, env)) => {
            let _ = writeln!(
                err,
                "Self-update isn't supported for this install ({}).\n\
                 Download the latest release from {RELEASES_URL}",
                env.exe.display()
            );
            1
        }
        Ok(_) => 0,
        Err(e) => report_error(&e, err),
    }
}

async fn update<F: Fetcher>(
    args: &UpdateArgs,
    fetcher: &F,
    manifest_url: &str,
    out: &mut dyn Write,
) -> UpdateResult<(Outcome, InstallEnv)> {
    let env = InstallEnv::from_process()?;
    let mut runner = SystemRunner;
    let outcome = Updater {
        fetcher,
        runner: &mut runner,
        env: &env,
        current: parse_version(env!("CARGO_PKG_VERSION"))?,
        pubkey: UPDATER_PUBKEY,
        manifest_url,
    }
    .run(
        Request {
            check_only: args.check,
            force: args.force,
        },
        out,
    )
    .await?;
    Ok((outcome, env))
}

fn report_error(e: &dyn std::fmt::Display, err: &mut dyn Write) -> u8 {
    let _ = writeln!(err, "error: {e}");
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use test_support::FakeFetcher;

    const URL: &str = "https://example.test/latest.json";

    async fn invoke(args: UpdateArgs, fetcher: FakeFetcher) -> (u8, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run_with(&args, &fetcher, URL, &mut out, &mut err).await;
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    fn manifest(version: &str) -> String {
        format!(r#"{{"version":"{version}","platforms":{{}}}}"#)
    }

    #[tokio::test]
    async fn check_exits_zero_either_way() {
        for version in ["99.0.0", "0.0.1"] {
            let args = UpdateArgs {
                check: true,
                force: false,
            };
            let fetcher = FakeFetcher::default().with(URL, manifest(version));
            let (code, out, err) = invoke(args, fetcher).await;
            assert_eq!(code, 0, "{out}{err}");
            assert!(out.contains(env!("CARGO_PKG_VERSION")), "{out}");
            assert!(err.is_empty());
        }
    }

    #[tokio::test]
    async fn up_to_date_exits_zero() {
        let fetcher = FakeFetcher::default().with(URL, manifest("0.0.1"));
        let (code, out, _) = invoke(UpdateArgs::default(), fetcher).await;
        assert_eq!(code, 0);
        assert!(out.contains("is up to date"), "{out}");
    }

    #[tokio::test]
    async fn dev_builds_point_to_the_release_page() {
        // The test binary runs from cargo's target dir: never installable.
        let args = UpdateArgs {
            check: false,
            force: true,
        };
        let fetcher = FakeFetcher::default().with(URL, manifest("99.0.0"));
        let (code, _, err) = invoke(args, fetcher).await;
        assert_eq!(code, 1);
        assert!(err.contains("isn't supported for this install"), "{err}");
        assert!(err.contains(RELEASES_URL), "{err}");
    }

    #[tokio::test]
    async fn failures_are_reported_on_stderr() {
        let (code, _, err) = invoke(UpdateArgs::default(), FakeFetcher::default()).await;
        assert_eq!(code, 1);
        assert!(err.starts_with("error: "), "{err}");
        assert!(err.contains("HTTP 404"), "{err}");
    }
}
