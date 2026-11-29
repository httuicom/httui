use std::io::Write;

use semver::Version;

use super::download::{format_mb, Fetcher, ASSET_LIMIT, MANIFEST_LIMIT};
use super::error::{UpdateError, UpdateResult};
use super::install::package::CommandRunner;
use super::install::{appimage, mac, package};
use super::layout::{detect_layout, platform_keys, InstallEnv, InstallLayout};
use super::manifest::{asset_file_name, Manifest, PlatformAsset};
use super::verify::verify_signature;

#[derive(Debug, Clone, Copy, Default)]
pub struct Request {
    pub check_only: bool,
    pub force: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Checked,
    UpToDate,
    Installed(Version),
    Unsupported,
}

/// One `httui update` run. Every external effect — network, process
/// environment, package manager, signing key — is injected.
pub struct Updater<'a, F, R> {
    pub fetcher: &'a F,
    pub runner: &'a mut R,
    pub env: &'a InstallEnv,
    pub current: Version,
    pub pubkey: &'a str,
    pub manifest_url: &'a str,
}

impl<F: Fetcher, R: CommandRunner> Updater<'_, F, R> {
    pub async fn run(&mut self, request: Request, out: &mut dyn Write) -> UpdateResult<Outcome> {
        writeln!(out, "Checking for updates...")?;
        let body = self
            .fetcher
            .fetch(self.manifest_url, MANIFEST_LIMIT, &mut |_| {})
            .await?;
        let manifest = Manifest::parse(&body)?;
        let latest = manifest.latest_version()?;
        let current = self.current.clone();
        let newer = latest > current;
        let up_to_date = format!("httui {current} is up to date (latest release: {latest}).");

        if request.check_only {
            let status = if newer {
                format!(
                    "httui {latest} is available (installed: {current}). \
                     Run `httui update` to install it."
                )
            } else {
                up_to_date
            };
            writeln!(out, "{status}")?;
            return Ok(Outcome::Checked);
        }
        if !newer && !request.force {
            writeln!(out, "{up_to_date}")?;
            return Ok(Outcome::UpToDate);
        }

        let Some(layout) = detect_layout(self.env, |cmd| self.env.has_command(cmd)) else {
            return Ok(Outcome::Unsupported);
        };
        let keys = platform_keys(&layout, &self.env.arch);
        let (_, asset) = manifest
            .asset(&keys)
            .ok_or_else(|| UpdateError::NoAsset(keys.join(" / ")))?;

        let data = self.download(asset, out).await?;
        writeln!(out, "Verifying signature...")?;
        verify_signature(self.pubkey, &data, &asset.signature)?;
        self.install(&layout, &data, out)?;
        let done =
            format!("Updated httui {current} -> {latest}. Restart httui to use the new version.");
        writeln!(out, "{done}")?;
        Ok(Outcome::Installed(latest))
    }

    async fn download(&self, asset: &PlatformAsset, out: &mut dyn Write) -> UpdateResult<Vec<u8>> {
        let name = asset_file_name(&asset.url);
        let mut announce = |length: Option<u64>| {
            // Progress lines are best effort; a closed stdout must not
            // abort the download.
            let _ = match length {
                Some(len) => writeln!(out, "Downloading {name} ({})...", format_mb(len)),
                None => writeln!(out, "Downloading {name}..."),
            };
        };
        self.fetcher
            .fetch(&asset.url, ASSET_LIMIT, &mut announce)
            .await
    }

    fn install(
        &mut self,
        layout: &InstallLayout,
        data: &[u8],
        out: &mut dyn Write,
    ) -> UpdateResult<()> {
        match layout {
            InstallLayout::MacBundle { bundle } => {
                writeln!(out, "Installing into {}...", bundle.display())?;
                mac::install_bundle(bundle, data)
            }
            InstallLayout::AppImage { file } => {
                writeln!(out, "Installing into {}...", file.display())?;
                appimage::install_appimage(file, data)
            }
            InstallLayout::SystemPackage(kind) => {
                writeln!(out, "Installing the {} package...", kind.suffix())?;
                let use_sudo = self.env.has_command("sudo");
                package::install_package(*kind, data, use_sudo, self.runner, out)
            }
        }
    }
}

#[cfg(test)]
#[path = "flow_tests.rs"]
mod tests;
