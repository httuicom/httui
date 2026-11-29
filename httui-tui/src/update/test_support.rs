//! Shared fixtures for the update tests: a throwaway minisign key, fake
//! `.app` bundles, in-memory `.tar.gz` archives and a network-free
//! fetcher.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use flate2::write::GzEncoder;
use flate2::Compression;

use super::download::Fetcher;
use super::error::{UpdateError, UpdateResult};

pub struct SigningKey {
    pair: minisign::KeyPair,
}

impl SigningKey {
    pub fn generate() -> Self {
        Self {
            pair: minisign::KeyPair::generate_unencrypted_keypair().unwrap(),
        }
    }

    /// Same encoding as `plugins.updater.pubkey` in tauri.conf.json.
    pub fn pubkey_b64(&self) -> String {
        STANDARD.encode(self.pair.pk.to_box().unwrap().into_string())
    }

    /// Same encoding as a manifest `signature` field.
    pub fn sign(&self, data: &[u8]) -> String {
        let sig = minisign::sign(
            Some(&self.pair.pk),
            &self.pair.sk,
            Cursor::new(data),
            Some("timestamp:0\tfile:test"),
            None,
        )
        .unwrap();
        STANDARD.encode(sig.into_string())
    }
}

/// Creates `<dir>/<name>/Contents/MacOS/httui-tui` holding `tui`.
pub fn fake_bundle(dir: &Path, name: &str, tui: &str) -> PathBuf {
    let bundle = dir.join(name);
    let macos = bundle.join("Contents").join("MacOS");
    std::fs::create_dir_all(&macos).unwrap();
    std::fs::write(macos.join("httui-tui"), tui).unwrap();
    bundle
}

/// gzip'd tar holding `entries` as executable files.
pub fn tar_gz(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    for (path, data) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        builder.append_data(&mut header, path, *data).unwrap();
    }
    builder.into_inner().unwrap().finish().unwrap()
}

/// Serves canned bodies by URL; unknown URLs answer HTTP 404.
#[derive(Default)]
pub struct FakeFetcher {
    bodies: HashMap<String, Vec<u8>>,
    hide_length: bool,
    pub requested: RefCell<Vec<String>>,
}

impl FakeFetcher {
    pub fn with(mut self, url: &str, body: impl Into<Vec<u8>>) -> Self {
        self.bodies.insert(url.to_string(), body.into());
        self
    }

    /// Behave like a chunked response with no `Content-Length`.
    pub fn without_length(mut self) -> Self {
        self.hide_length = true;
        self
    }
}

impl Fetcher for FakeFetcher {
    async fn fetch(
        &self,
        url: &str,
        _limit: u64,
        on_length: &mut dyn FnMut(Option<u64>),
    ) -> UpdateResult<Vec<u8>> {
        self.requested.borrow_mut().push(url.to_string());
        let body = self
            .bodies
            .get(url)
            .ok_or_else(|| UpdateError::HttpStatus {
                url: url.to_string(),
                status: 404,
            })?;
        on_length((!self.hide_length).then_some(body.len() as u64));
        Ok(body.clone())
    }
}
