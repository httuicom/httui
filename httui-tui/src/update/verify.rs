use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use minisign_verify::{PublicKey, Signature};

use super::error::{UpdateError, UpdateResult};

/// Base64 of the minisign public key text that signs release assets.
/// Must stay equal to `plugins.updater.pubkey` in
/// `httui-desktop/src-tauri/tauri.conf.json` (enforced by a test): both
/// updaters trust the same signing key.
pub const UPDATER_PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IERGRkJGNEFDREI1Qjk5RUYKUldUdm1WdmJyUFQ3MzhjYmJRUUdJUUd4MXZZZ1ZZU2F5L0dDQ1NXOXVJKzFSRDhvVEJEbkViS20K";

/// Checks `data` against a manifest `signature` (base64 of the `.sig`
/// file text) using `pubkey_b64` (base64 of the public key file text).
pub fn verify_signature(pubkey_b64: &str, data: &[u8], signature_b64: &str) -> UpdateResult<()> {
    let key_text = decode_text(pubkey_b64, "public key")?;
    let key = PublicKey::decode(&key_text)
        .map_err(|e| UpdateError::Signature(format!("bad public key: {e}")))?;
    let sig_text = decode_text(signature_b64, "signature")?;
    let signature = Signature::decode(&sig_text)
        .map_err(|e| UpdateError::Signature(format!("bad signature: {e}")))?;
    // Release signatures are prehashed (minisign `ED`); legacy
    // non-prehashed signatures are refused.
    key.verify(data, &signature, false)
        .map_err(|e| UpdateError::Signature(e.to_string()))
}

fn decode_text(b64: &str, what: &str) -> UpdateResult<String> {
    let bytes = STANDARD
        .decode(b64.trim())
        .map_err(|e| UpdateError::Signature(format!("{what} is not base64: {e}")))?;
    String::from_utf8(bytes).map_err(|_| UpdateError::Signature(format!("{what} is not UTF-8")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::test_support::SigningKey;

    #[test]
    fn accepts_a_valid_signature() {
        let key = SigningKey::generate();
        let sig = key.sign(b"payload");
        verify_signature(&key.pubkey_b64(), b"payload", &sig).unwrap();
    }

    #[test]
    fn rejects_tampered_data() {
        let key = SigningKey::generate();
        let sig = key.sign(b"payload");
        let err = verify_signature(&key.pubkey_b64(), b"payloaD", &sig).unwrap_err();
        assert!(matches!(err, UpdateError::Signature(_)), "{err}");
        assert!(err.to_string().contains("nothing was installed"));
    }

    #[test]
    fn rejects_a_signature_from_another_key() {
        let signer = SigningKey::generate();
        let other = SigningKey::generate();
        let sig = signer.sign(b"payload");
        let err = verify_signature(&other.pubkey_b64(), b"payload", &sig).unwrap_err();
        assert!(matches!(err, UpdateError::Signature(_)));
    }

    #[test]
    fn real_release_signature_fails_against_a_foreign_key() {
        let manifest = crate::update::manifest::Manifest::parse(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/latest.json"
        )))
        .unwrap();
        let asset = &manifest.platforms["darwin-aarch64-app"];
        // Decodes cleanly against the embedded key (same key id), but the
        // bytes are not the real archive.
        let err =
            verify_signature(UPDATER_PUBKEY, b"not the archive", &asset.signature).unwrap_err();
        assert!(matches!(err, UpdateError::Signature(_)));
        let other = SigningKey::generate();
        let err = verify_signature(&other.pubkey_b64(), b"x", &asset.signature).unwrap_err();
        assert!(matches!(err, UpdateError::Signature(_)));
    }

    #[test]
    fn rejects_garbage_encodings() {
        let key = SigningKey::generate();
        let sig = key.sign(b"payload");
        let not_b64 = verify_signature(&key.pubkey_b64(), b"payload", "%%%").unwrap_err();
        assert!(
            not_b64.to_string().contains("signature is not base64"),
            "{not_b64}"
        );

        let not_utf8 = STANDARD.encode([0xff, 0xfe]);
        let err = verify_signature(&not_utf8, b"payload", &sig).unwrap_err();
        assert!(err.to_string().contains("public key is not UTF-8"), "{err}");

        let not_a_key = STANDARD.encode("untrusted comment: x\nnot-a-key\n");
        let err = verify_signature(&not_a_key, b"payload", &sig).unwrap_err();
        assert!(err.to_string().contains("bad public key"), "{err}");

        let not_a_sig = STANDARD.encode("untrusted comment: x\nnope\n");
        let err = verify_signature(&key.pubkey_b64(), b"payload", &not_a_sig).unwrap_err();
        assert!(err.to_string().contains("bad signature"), "{err}");
    }

    #[test]
    fn embedded_key_matches_the_desktop_updater_config() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../httui-desktop/src-tauri/tauri.conf.json"
        );
        let conf: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(
            conf["plugins"]["updater"]["pubkey"].as_str(),
            Some(UPDATER_PUBKEY),
            "UPDATER_PUBKEY drifted from tauri.conf.json"
        );
    }
}
