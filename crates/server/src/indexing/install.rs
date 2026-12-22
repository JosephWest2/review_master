//! Fetch an indexer release, check it against the pinned checksum, then
//! unpack it into its own directory. Nothing from a download runs or moves
//! into place before the check passes.
use super::{Format, Recipe};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    time::Duration,
};

/// Larger than any indexer release, small enough to stop a runaway download.
const MAX_DOWNLOAD: u64 = 512 << 20;

/// The installed executable for this version, if there is one.
pub(crate) fn installed(recipe: &Recipe, data: &Path, version: &str) -> Option<PathBuf> {
    let program = recipe.home(data).join(version).join(recipe.program);
    program.is_file().then_some(program)
}

/// Install the release a setting names and return the executable.
pub(crate) fn install(recipe: &Recipe, release: &Value, data: &Path) -> Result<PathBuf> {
    let version = release["version"].as_str().context("No indexer version")?;
    if let Some(program) = installed(recipe, data, version) {
        return Ok(program);
    }
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let platform = recipe
        .platform()
        .with_context(|| format!("{} publishes no build for {os} on {arch}", recipe.indexer))?;
    let expected = release["sha256"][platform]
        .as_str()
        .with_context(|| format!("No pinned checksum for {platform} in {}", recipe.setting()))?;
    let url = release["url"]
        .as_str()
        .unwrap_or_default()
        .replace("{version}", version)
        .replace("{platform}", platform);
    let home = recipe.home(data);
    fs::create_dir_all(&home)?;
    let work = tempfile::Builder::new()
        .prefix(".install-")
        .tempdir_in(&home)?;
    let archive = work.path().join("download");
    let actual = download(&url, &archive)?;
    ensure!(
        actual.eq_ignore_ascii_case(expected),
        "The download from {url} does not match the pinned checksum (expected {expected}, got {actual}). Nothing was installed."
    );
    let unpacked = work.path().join("unpacked");
    fs::create_dir(&unpacked)?;
    unpack(&recipe.format, &archive, &unpacked, recipe.program)?;
    let program = unpacked.join(recipe.program);
    ensure!(
        program.is_file(),
        "The {} release has no {}",
        recipe.indexer,
        recipe.program
    );
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;
    let target = home.join(version);
    // Another install of the same version may have finished first.
    if let Err(e) = fs::rename(&unpacked, &target)
        && installed(recipe, data, version).is_none()
    {
        return Err(e.into());
    }
    Ok(target.join(recipe.program))
}

pub(crate) fn remove(recipe: &Recipe, data: &Path) -> Result<bool> {
    match fs::remove_dir_all(recipe.home(data)) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Save the response body and return its SHA-256 in hex.
fn download(url: &str, to: &Path) -> Result<String> {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(600)))
        .build()
        .into();
    let mut response = agent
        .get(url)
        .call()
        .with_context(|| format!("Cannot download {url}"))?;
    let mut body = response
        .body_mut()
        .with_config()
        .limit(MAX_DOWNLOAD)
        .reader();
    let mut file = fs::File::create(to)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    loop {
        let n = body
            .read(&mut buffer)
            .with_context(|| format!("The download from {url} stopped. Nothing was installed."))?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        file.write_all(&buffer[..n])?;
    }
    file.sync_all()?;
    Ok(format!("{:x}", hash.finalize()))
}

fn unpack(format: &Format, archive: &Path, into: &Path, program: &str) -> Result<()> {
    let gzip = flate2::read::GzDecoder::new(fs::File::open(archive)?);
    match format {
        Format::Gzip => {
            let mut out = fs::File::create(into.join(program))?;
            std::io::copy(&mut gzip.take(MAX_DOWNLOAD * 4), &mut out)?;
        }
        Format::TarGz => {
            let mut tar = tar::Archive::new(gzip);
            for entry in tar.entries()? {
                let mut entry = entry?;
                let path = entry.path()?.into_owned();
                // Only plain files and directories, each strictly inside.
                let kind = entry.header().entry_type();
                let inside = path
                    .components()
                    .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
                if !inside || !(kind.is_file() || kind.is_dir()) {
                    bail!(
                        "The archive holds {} outside plain files. Nothing was installed.",
                        path.display()
                    );
                }
                let target = into.join(&path);
                if kind.is_dir() {
                    fs::create_dir_all(&target)?;
                } else {
                    if let Some(parent) = target.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    let mut out = fs::File::create(&target)?;
                    std::io::copy(&mut entry, &mut out)?;
                }
            }
        }
    }
    Ok(())
}
