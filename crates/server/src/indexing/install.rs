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

// A version can be republished or moved. Concurrent installs with different
// pins must never replace the executable another build is about to start.
pub(super) fn target(recipe: &Recipe, data: &Path, release: &Value) -> PathBuf {
    let key = format!("{:?}:{release}", recipe.platform());
    recipe
        .home(data)
        .join(blake3::hash(key.as_bytes()).to_string())
}

pub(crate) fn installed(recipe: &Recipe, data: &Path, release: &Value) -> Option<PathBuf> {
    let program = target(recipe, data, release).join(recipe.program);
    program.is_file().then_some(program)
}

fn fingerprint(program: &Path) -> Result<String> {
    let mut hash = blake3::Hasher::new();
    hash.update_reader(fs::File::open(program)?)?;
    Ok(hash.finalize().to_string())
}

// Dropping a spawn_blocking task does not stop it. Close its sockets and
// serialize cancellation with publication of the executable and the index.
#[derive(Default)]
pub(crate) struct Transfer {
    pub(super) notify: tokio::sync::Notify,
    state: std::sync::Mutex<State>,
}

#[derive(Default)]
struct State {
    cancelled: bool,
    attached: bool,
    agent: Option<ureq::Agent>,
}

impl Transfer {
    pub(super) fn cancel(&self) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.attached {
            return false;
        }
        state.cancelled = true;
        self.notify.notify_one();
        if let Some(agent) = state.agent.take() {
            drop(state);
            agent.shutdown();
        }
        true
    }

    pub(super) fn cancelled(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cancelled
    }

    pub(crate) fn attach(&self, file: tempfile::NamedTempFile, path: &Path) -> Result<()> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        ensure!(!state.cancelled, "Build cancelled");
        file.persist(path)?;
        state.attached = true;
        Ok(())
    }
}

/// Install the release a setting names and return the executable.
pub(crate) fn install(
    transfer: &Transfer,
    recipe: &Recipe,
    release: &Value,
    data: &Path,
    environment: &[(String, String)],
) -> Result<PathBuf> {
    let version = release["version"].as_str().context("No indexer version")?;
    if let Some(program) = installed(recipe, data, release) {
        ensure!(
            fs::read_to_string(program.with_extension("hash")).ok() == Some(fingerprint(&program)?),
            "The installed executable has changed. Remove the indexer and install it again."
        );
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
    let actual = download(transfer, &url, &archive, environment)?;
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
    fs::write(program.with_extension("hash"), fingerprint(&program)?)?;
    let target = target(recipe, data, release);
    let state = transfer
        .state
        .lock()
        .map_err(|_| anyhow::anyhow!("Install stopped"))?;
    ensure!(!state.cancelled, "Install cancelled");
    // Another install of the same version may have finished first.
    if let Err(e) = fs::rename(&unpacked, &target)
        && installed(recipe, data, release).is_none()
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
fn download(
    transfer: &Transfer,
    url: &str,
    to: &Path,
    environment: &[(String, String)],
) -> Result<String> {
    use ureq::tls::{PemItem, RootCerts, TlsConfig, TlsProvider, parse_pem};
    let get = |key: &str| {
        environment
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    };
    let roots = if let Some(path) = get("SSL_CERT_FILE") {
        let pem = fs::read(path).context("Cannot read SSL_CERT_FILE")?;
        let certs: Vec<_> = parse_pem(&pem)
            .filter_map(|item| match item {
                Ok(PemItem::Certificate(cert)) => Some(cert),
                _ => None,
            })
            .collect();
        ensure!(!certs.is_empty(), "No certificates in SSL_CERT_FILE");
        RootCerts::from(certs)
    } else {
        RootCerts::PlatformVerifier
    };
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(roots)
        .build();
    let mut config = ureq::Agent::config_builder();
    if let Some(uri) = get("HTTPS_PROXY").or_else(|| get("HTTP_PROXY")) {
        let proxy = ureq::Proxy::new(uri).context("Invalid download proxy")?;
        let mut builder = ureq::Proxy::builder(proxy.protocol())
            .host(proxy.host())
            .port(proxy.port());
        if let Some(user) = proxy.username() {
            builder = builder.username(user);
        }
        if let Some(pass) = proxy.password() {
            builder = builder.password(pass);
        }
        for host in get("NO_PROXY").unwrap_or_default().split(',') {
            builder = builder.no_proxy(host.trim());
        }
        config = config.proxy(Some(builder.build()?));
    }
    let agent: ureq::Agent = config
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_global(Some(super::DOWNLOAD_TIMEOUT))
        .build()
        .into();
    {
        let mut state = transfer
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("Install stopped"))?;
        ensure!(!state.cancelled, "Install cancelled");
        state.agent = Some(agent.clone());
    }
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
