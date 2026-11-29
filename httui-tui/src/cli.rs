use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

/// Notes — terminal edition.
///
/// Edits a vault of markdown notes with executable HTTP / DB / E2E blocks.
/// The vault to open is the `active_vault` registered in the shared
/// database; switching/adding vaults is done from inside the TUI
/// (mirrors the desktop). On the very first run you'll be prompted for
/// a path on stdin.
#[derive(Debug, Parser)]
#[command(name = "httui-tui", version, about)]
pub struct Cli {
    /// Override the config file location.
    #[arg(long, value_name = "FILE")]
    pub config: Option<PathBuf>,

    /// Override the data directory (where the SQLite registry lives).
    /// Defaults to `httui_core::paths::default_data_dir()`. Useful for
    /// running the binary against a sandboxed database in tests / dev.
    #[arg(long, value_name = "DIR")]
    pub data_dir: Option<PathBuf>,

    /// Logging verbosity: trace | debug | info | warn | error.
    #[arg(long, default_value = "info")]
    pub log_level: String,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Download and install the latest httui release.
    Update(UpdateArgs),
}

#[derive(Debug, Default, Args)]
pub struct UpdateArgs {
    /// Only report whether a newer release exists; download nothing.
    #[arg(long)]
    pub check: bool,

    /// Reinstall even when already on the latest release.
    #[arg(long, conflicts_with = "check")]
    pub force: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("httui-tui").chain(args.iter().copied()))
    }

    #[test]
    fn no_subcommand_opens_the_tui() {
        let cli = parse(&["--log-level", "debug"]).unwrap();
        assert!(cli.command.is_none());
        assert_eq!(cli.log_level, "debug");
    }

    fn update_args(args: &[&str]) -> Option<(bool, bool)> {
        let Command::Update(update) = parse(args).unwrap().command?;
        Some((update.check, update.force))
    }

    #[test]
    fn update_flags_parse() {
        assert_eq!(update_args(&["update"]), Some((false, false)));
        assert_eq!(update_args(&["update", "--check"]), Some((true, false)));
        assert_eq!(update_args(&["update", "--force"]), Some((false, true)));
        assert_eq!(update_args(&[]), None);
    }

    #[test]
    fn check_and_force_conflict() {
        assert!(parse(&["update", "--check", "--force"]).is_err());
        assert!(parse(&["upgrade"]).is_err());
    }
}
