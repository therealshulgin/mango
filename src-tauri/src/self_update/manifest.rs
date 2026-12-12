//! What a release says of itself in `mango-update.json`: its version, and the size and SHA-256 of
//! its `Mango.exe`, signed with the release key. Nothing in it is used before its signature is
//! checked.

use base64::Engine as _;
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::Deserialize;
use std::fmt;

/// Public half of the release key (Ed25519). The private half signs each release, and stays off
/// the repository.
pub(super) const RELEASE_KEY: [u8; 32] = [
    0x64, 0x54, 0xB6, 0xD0, 0x3E, 0xE6, 0x6C, 0xE9,
    0x0F, 0x5E, 0xDB, 0xF5, 0xEB, 0x04, 0xF7, 0xA5,
    0xD4, 0x7C, 0xD5, 0xC7, 0x75, 0xA4, 0xF9, 0x1B,
    0xC3, 0xEF, 0x0F, 0xE8, 0xF5, 0xE4, 0xF1, 0x59,
];

/// The largest exe a manifest may describe. Mango weighs about 8 MB.
pub(super) const MAX_EXE: u64 = 64 * 1024 * 1024;

/// `MAJOR.MINOR.PATCH`, digits only: it goes into a URL, and into the signed text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u64, u64, u64);

impl Version {
    pub fn parse(raw: &str) -> Option<Self> {
        let numbers = raw
            .split('.')
            .map(|part| {
                let canonical = part == "0" || !part.starts_with('0');
                let digits = !part.is_empty() && part.len() <= 9 && part.bytes().all(|b| b.is_ascii_digit());
                if canonical && digits {
                    part.parse().ok()
                } else {
                    None
                }
            })
            .collect::<Option<Vec<u64>>>()?;
        match numbers[..] {
            [major, minor, patch] => Some(Version(major, minor, patch)),
            _ => None,
        }
    }

    /// This build's version. `None` for one with a suffix, which never updates itself.
    pub fn current() -> Option<Self> {
        Self::parse(env!("CARGO_PKG_VERSION"))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// `mango-update.json` as published.
#[derive(Deserialize)]
struct Published {
    version: String,
    size: u64,
    sha256: String,
    signature: String,
}

/// A release whose description the key signed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub version: Version,
    pub size: u64,
    /// Uppercase hex.
    pub sha256: String,
}

/// The text the signature covers: one field a line, in this order. The signing tool writes the
/// same.
pub fn signed_text(version: Version, size: u64, sha256: &str) -> String {
    format!("mango-update/1\nversion {version}\nsize {size}\nsha256 {sha256}\n")
}

/// The manifest, once its signature by `key` is checked. `SELF_UPDATE_SIGNATURE` otherwise, and
/// for a field the signing tool would not write.
pub fn verify(bytes: &[u8], key: &[u8; 32]) -> Result<Manifest, String> {
    let refused = || "SELF_UPDATE_SIGNATURE".to_string();
    let published: Published = serde_json::from_slice(bytes).map_err(|_| refused())?;
    let version = Version::parse(&published.version).ok_or_else(refused)?;
    let sha256 = published.sha256.to_ascii_uppercase();
    let hex = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit());
    if !hex || published.size == 0 || published.size > MAX_EXE {
        return Err(refused());
    }
    let signature = base64::engine::general_purpose::STANDARD
        .decode(published.signature.trim())
        .map_err(|_| refused())?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(signed_text(version, published.size, &sha256).as_bytes(), &signature)
        .map_err(|_| refused())?;
    Ok(Manifest { version, size: published.size, sha256 })
}
