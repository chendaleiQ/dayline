//! Only signed tags can select an asset. Neither the webview nor the index
//! supplies a URL, destination path, installer arguments, or executable name.
use anyhow::{Context, Result, ensure};
use ring::signature::{ED25519, UnparsedPublicKey};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

mod package;
mod transfer;
#[cfg(windows)]
pub use transfer::{Progress, Transfer};
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod winhttp;
#[cfg(windows)]
pub use windows::{check, download, entry, handoff};

const CURRENT: &str = concat!("v", env!("CARGO_PKG_VERSION"));
const KEY: &str = include_str!("../../../deploy/index.pub");
const MAX_INDEX: u64 = 2 << 20;
const MAX_PACKAGE: u64 = 2 << 30;
const PORTABLE: &str = "Dayline-Win64.zip";
const SETUP: &str = "Dayline-Setup.exe";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Cos,
    Origin,
}

impl Source {
    fn other(self) -> Self {
        match self {
            Self::Cos => Self::Origin,
            Self::Origin => Self::Cos,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
}

#[derive(Deserialize)]
struct Index {
    schema: u32,
    product: String,
    releases: Vec<Release>,
}

#[derive(Deserialize)]
struct Release {
    tag: String,
    size: u64,
    sha256: String,
    setup_size: u64,
    setup_sha256: String,
}

impl Release {
    fn asset(&self, installed: bool) -> (&'static str, u64, &str) {
        if installed {
            (SETUP, self.setup_size, &self.setup_sha256)
        } else {
            (PORTABLE, self.size, &self.sha256)
        }
    }
}

#[derive(Serialize)]
pub struct Info {
    current: &'static str,
    latest: String,
    versions: Vec<String>,
    automatic: bool,
}

fn version(tag: &str) -> Result<Version> {
    let v = Version::parse(tag.strip_prefix('v').context("缺少版本前缀")?)?;
    ensure!(
        v.pre.is_empty() && v.build.is_empty() && v.major.max(v.minor).max(v.patch) <= 65535,
        "无效版本号"
    );
    Ok(v)
}

fn verify(bytes: &[u8], key: &[u8]) -> Result<Vec<Release>> {
    ensure!(bytes.len() as u64 <= MAX_INDEX, "更新清单过大");
    let envelope: Envelope = serde_json::from_slice(bytes)?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(
            envelope.payload.as_bytes(),
            &hex::decode(envelope.signature)?,
        )
        .map_err(|_| anyhow::anyhow!("更新清单签名无效"))?;
    let index: Index = serde_json::from_str(&envelope.payload)?;
    ensure!(
        index.schema == 1 && index.product == "dayline" && (1..=10).contains(&index.releases.len()),
        "无效的 Dayline 更新清单"
    );
    let mut previous = None;
    for release in &index.releases {
        let v = version(&release.tag)?;
        ensure!(
            previous.as_ref().is_none_or(|prev| prev > &v),
            "版本顺序错误"
        );
        previous = Some(v);
        for installed in [true, false] {
            let (_, size, digest) = release.asset(installed);
            ensure!(
                (1..=MAX_PACKAGE).contains(&size)
                    && digest.len() == 64
                    && digest
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                "无效的更新包信息"
            );
        }
    }
    Ok(index.releases)
}

// The origin publishes the canonical index. Only fall back if it cannot
// supply a valid signed envelope. Never merge releases from two snapshots.
fn signed_index(
    key: &[u8],
    mut fetch: impl FnMut(Source) -> Result<Vec<u8>>,
) -> Result<(Vec<u8>, Vec<Release>)> {
    let mut load = |source| {
        let bytes = fetch(source)?;
        let releases = verify(&bytes, key)?;
        Ok::<_, anyhow::Error>((bytes, releases))
    };
    load(Source::Origin).or_else(|_| load(Source::Cos))
}

fn copy_verified(input: impl Read, mut out: impl Write, size: u64, digest: &str) -> Result<()> {
    let mut input = input.take(size + 1);
    let mut bytes = vec![0; 128 * 1024];
    let mut hash = Sha256::new();
    let mut total = 0;
    loop {
        let n = input.read(&mut bytes)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        ensure!(total <= size, "更新包超过签名大小");
        hash.update(&bytes[..n]);
        out.write_all(&bytes[..n])?;
    }
    ensure!(
        total == size && hex::encode(hash.finalize()) == digest,
        "更新包校验失败"
    );
    Ok(())
}

pub fn automatic(home: &Path) -> bool {
    match fs::read(home.join("auto-update")) {
        Ok(bytes) => bytes == b"true",
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

pub fn set_automatic(home: &Path, enabled: bool) -> Result<()> {
    crate::model::store(&home.join("auto-update"), &enabled)
}
