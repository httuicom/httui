use std::collections::HashMap;

use semver::Version;
use serde::Deserialize;

use super::error::{UpdateError, UpdateResult};

/// Same manifest the desktop (Tauri) updater polls.
pub const MANIFEST_URL: &str =
    "https://github.com/httuicom/httui/releases/latest/download/latest.json";

pub const RELEASES_URL: &str = "https://github.com/httuicom/httui/releases/latest";

/// The subset of the Tauri updater manifest the TUI needs. Unknown
/// fields (`notes`, `pub_date`, …) are ignored.
#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    pub version: String,
    pub platforms: HashMap<String, PlatformAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PlatformAsset {
    /// Base64 of the minisign `.sig` file text.
    pub signature: String,
    pub url: String,
}

impl Manifest {
    pub fn parse(bytes: &[u8]) -> UpdateResult<Self> {
        serde_json::from_slice(bytes).map_err(|e| UpdateError::Manifest(e.to_string()))
    }

    pub fn latest_version(&self) -> UpdateResult<Version> {
        parse_version(&self.version)
    }

    /// Returns the asset of the first key in `keys` the release ships.
    pub fn asset<'a>(&'a self, keys: &[String]) -> Option<(&'a str, &'a PlatformAsset)> {
        keys.iter().find_map(|key| {
            self.platforms
                .get_key_value(key.as_str())
                .map(|(k, asset)| (k.as_str(), asset))
        })
    }
}

/// Parses a release version, tolerating a leading `v` (tag style).
pub fn parse_version(raw: &str) -> UpdateResult<Version> {
    let trimmed = raw.trim();
    let bare = trimmed.strip_prefix('v').unwrap_or(trimmed);
    Version::parse(bare).map_err(|e| UpdateError::Version {
        value: raw.to_string(),
        message: e.to_string(),
    })
}

/// Last path segment of a download URL, for progress messages.
pub fn asset_file_name(url: &str) -> &str {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    path.rsplit('/').find(|s| !s.is_empty()).unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/latest.json"
    ));

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_the_published_manifest_shape() {
        let manifest = Manifest::parse(FIXTURE.as_bytes()).unwrap();
        assert_eq!(manifest.latest_version().unwrap(), Version::new(0, 4, 6));
        let (key, asset) = manifest.asset(&keys(&["darwin-aarch64-app"])).unwrap();
        assert_eq!(key, "darwin-aarch64-app");
        assert!(asset.url.ends_with("/httui_aarch64.app.tar.gz"));
        assert!(!asset.signature.is_empty());
        for key in [
            "darwin-x86_64-app",
            "linux-x86_64-appimage",
            "linux-x86_64-deb",
            "linux-x86_64-rpm",
        ] {
            assert!(manifest.platforms.contains_key(key), "missing {key}");
        }
    }

    #[test]
    fn asset_falls_through_to_later_keys() {
        let manifest = Manifest::parse(FIXTURE.as_bytes()).unwrap();
        let (key, _) = manifest
            .asset(&keys(&["darwin-riscv-app", "linux-x86_64"]))
            .unwrap();
        assert_eq!(key, "linux-x86_64");
        assert!(manifest.asset(&keys(&["plan9-mips"])).is_none());
        assert!(manifest.asset(&[]).is_none());
    }

    #[test]
    fn rejects_malformed_manifests() {
        let err = Manifest::parse(b"{\"version\": 1}").unwrap_err();
        assert!(matches!(err, UpdateError::Manifest(_)));
        let err = Manifest::parse(b"<html>").unwrap_err();
        assert!(err.to_string().starts_with("invalid update manifest"));
    }

    #[test]
    fn version_parsing_accepts_tag_prefix() {
        assert_eq!(parse_version("v1.2.3").unwrap(), Version::new(1, 2, 3));
        assert_eq!(parse_version(" 0.4.7 ").unwrap(), Version::new(0, 4, 7));
        let err = parse_version("latest").unwrap_err();
        assert!(err.to_string().contains("\"latest\""), "{err}");
    }

    #[test]
    fn version_ordering_is_semver() {
        let v = |s| parse_version(s).unwrap();
        assert!(v("0.4.10") > v("0.4.9"));
        assert!(v("0.5.0") > v("0.5.0-rc.1"));
        assert!(v("0.4.6") < v("0.4.7"));
    }

    #[test]
    fn file_name_is_the_last_url_segment() {
        assert_eq!(
            asset_file_name("https://x/releases/download/v1/httui_x64.app.tar.gz"),
            "httui_x64.app.tar.gz"
        );
        assert_eq!(asset_file_name("https://x/a.deb?sig=1#frag"), "a.deb");
        assert_eq!(asset_file_name("https://x/dir/"), "dir");
        assert_eq!(asset_file_name("plain"), "plain");
    }
}
