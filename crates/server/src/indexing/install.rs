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

pub(super) fn fingerprint(program: &Path) -> Result<String> {
    let mut hash = blake3::Hasher::new();
    hash.update_reader(fs::File::open(program)?)?;
    // These run more than the program itself.
    let root = match program.file_name().and_then(|n| n.to_str()) {
        Some("node") => program.parent(),
        Some("scip-dotnet.dll") => program.ancestors().nth(4),
        _ => None,
    };
    if let Some(root) = root {
        let mut dirs = vec![root.to_owned()];
        while let Some(dir) = dirs.pop() {
            let mut entries = fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                let path = e.path();
                if path == program.with_extension("hash") || path == program {
                    continue;
                }
                let kind = e.file_type()?;
                ensure!(kind.is_file() || kind.is_dir(), "Unexpected indexer file");
                hash.update(path.strip_prefix(root)?.as_os_str().as_encoded_bytes())
                    .update(&[0]);
                if kind.is_dir() {
                    dirs.push(path)
                } else {
                    hash.update(
                        blake3::Hasher::new()
                            .update_reader(fs::File::open(path)?)?
                            .finalize()
                            .as_bytes(),
                    );
                }
            }
        }
    }
    Ok(hash.finalize().to_string())
}

// Serialize directory creation and sweeping, but allow concurrent downloads.
// The OS releases an install's directory lock even if the daemon is killed.
pub(super) fn staging(home: &Path) -> Result<(tempfile::TempDir, fs::File)> {
    fs::create_dir_all(home)?;
    let guard = fs::File::open(home)?;
    guard.lock()?;
    for e in fs::read_dir(home)? {
        let e = e?;
        if e.file_name().as_encoded_bytes().starts_with(b".install-")
            && e.file_type()?.is_dir()
            && let Ok(dir) = fs::File::open(e.path())
            && dir.try_lock().is_ok()
        {
            fs::remove_dir_all(e.path())?;
        }
    }
    let work = tempfile::Builder::new()
        .prefix(".install-")
        .tempdir_in(home)?;
    let lock = fs::File::open(work.path())?;
    lock.lock()?;
    Ok((work, lock))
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
    pub(crate) fn cancel(&self) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        // An attached index stays, but nothing may follow from this build.
        state.cancelled = true;
        if state.attached {
            return false;
        }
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
    let (work, _lock) = staging(&recipe.home(data))?;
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
    let unpacked = work.path().join("unpacked");
    fs::create_dir(&unpacked)?;
    let archive = work.path().join("download");
    let mut budget = 512 << 20;
    let mut fetch = |pin: &Value, platform: &str, into: &Path, part: Part| -> Result<()> {
        ensure!(!transfer.cancelled(), "Install cancelled");
        let version = pin["version"].as_str().context("No indexer version")?;
        let expected = pin["sha256"][platform].as_str().with_context(|| {
            format!("No pinned checksum for {platform} in {}", recipe.setting())
        })?;
        let url = pin["url"]
            .as_str()
            .unwrap_or_default()
            .replace("{version}", version)
            .replace("{platform}", platform);
        let actual = download(transfer, &url, &archive, environment)?;
        ensure!(
            actual.eq_ignore_ascii_case(expected),
            "The download from {url} does not match the pinned checksum (expected {expected}, got {actual}). Nothing was installed."
        );
        unpack(&archive, into, part, &mut budget)
    };
    match recipe.format {
        Format::Gzip => fetch(release, platform, &unpacked, Part::Gzip(recipe.program))?,
        Format::TarGz => fetch(release, platform, &unpacked, Part::Tar)?,
        Format::Zip => fetch(release, platform, &unpacked, Part::Zip)?,
        Format::File => fetch(release, platform, &unpacked, Part::File(recipe.program))?,
        Format::Node(script) => {
            ensure!(
                super::valid_release(recipe.language, release),
                "Invalid Node release"
            );
            fetch(&release["node"], platform, &unpacked, Part::Node)?;
            let package = unpacked.join("package");
            fetch(release, "any", &package, Part::Package)?;
            ensure!(
                package.join(script).is_file(),
                "Missing indexer script {script}"
            );
            for (name, pin) in release["packages"].as_object().unwrap() {
                fetch(
                    pin,
                    "any",
                    &unpacked.join("node_modules").join(name),
                    Part::Package,
                )?;
            }
        }
    }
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

enum Part {
    Gzip(&'static str),
    File(&'static str),
    Tar,
    Node,
    Package,
    Zip,
}

/// A NuGet package. Only the tool itself and its license are taken.
fn unzip(archive: &Path, into: &Path, remaining: &mut u64) -> Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(archive)?)?;
    let mut size = 0u64;
    for i in 0..zip.len() {
        size = size.saturating_add(zip.by_index(i)?.size());
    }
    ensure!(size <= *remaining, "Expanded indexer release is too large");
    *remaining -= size;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.name()?.into_owned();
        let path = Path::new(&name);
        if entry.is_dir() || !(name.starts_with("tools/") || name == "LICENSE") {
            continue;
        }
        let inside = path.components().all(|c| matches!(c, Component::Normal(_)));
        ensure!(
            inside && !name.contains('\\') && !entry.is_symlink(),
            "The archive holds {name} outside plain files. Nothing was installed."
        );
        let target = into.join(path);
        fs::create_dir_all(target.parent().unwrap())?;
        // The size in the archive's list need not be true.
        let size = entry.size();
        let mut out = fs::File::create_new(target)?;
        let written = std::io::copy(&mut entry.by_ref().take(size + 1), &mut out)?;
        ensure!(written == size, "{name} in the archive has another size");
    }
    Ok(())
}

fn unpack(archive: &Path, into: &Path, part: Part, remaining: &mut u64) -> Result<()> {
    if let Part::File(name) = part {
        fs::rename(archive, into.join(name))?;
        return Ok(());
    }
    if let Part::Zip = part {
        return unzip(archive, into, remaining);
    }
    // Count the entire expanded stream (including tar headers and ignored
    // members) before extracting anything. Share one budget across packages.
    let gzip = || Ok::<_, std::io::Error>(flate2::read::GzDecoder::new(fs::File::open(archive)?));
    let size = std::io::copy(&mut gzip()?.take(*remaining + 1), &mut std::io::sink())?;
    ensure!(size <= *remaining, "Expanded indexer release is too large");
    *remaining -= size;
    let mut reader = gzip()?.take(size);
    if let Part::Gzip(name) = part {
        std::io::copy(&mut reader, &mut fs::File::create(into.join(name))?)?;
        return Ok(());
    }
    let mut tar = tar::Archive::new(reader);
    for entry in tar.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let kind = entry.header().entry_type();
        let inside = path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
        // Node's distribution also contains npm and symlinks. Only the
        // runtime itself is selected, never unpack the rest.
        let relative = match part {
            Part::Node if !path.ends_with("bin/node") => continue,
            Part::Node => Path::new("node"),
            Part::Package => {
                path.strip_prefix(path.components().next().context("Empty package path")?)?
            }
            _ => path.as_path(),
        };
        if !inside || !(kind.is_file() || kind.is_dir()) {
            bail!(
                "The archive holds {} outside plain files. Nothing was installed.",
                path.display()
            );
        }
        let target = into.join(relative);
        if kind.is_dir() {
            fs::create_dir_all(target)?;
        } else {
            fs::create_dir_all(target.parent().unwrap())?;
            let mut out = fs::File::create_new(target)?;
            std::io::copy(&mut entry, &mut out)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_expansion_before_writing_and_only_sweeps_abandoned_installs() {
        let home = tempfile::tempdir().unwrap();
        let (live, _lock) = staging(home.path()).unwrap();
        let old = home.path().join(".install-abandoned");
        fs::create_dir(&old).unwrap();
        fs::write(old.join("download"), "partial").unwrap();
        let (other, _lock2) = staging(home.path()).unwrap();
        assert!(live.path().exists() && !old.exists());
        let archive = live.path().join("archive");
        let mut gz = flate2::write::GzEncoder::new(
            fs::File::create(&archive).unwrap(),
            flate2::Compression::fast(),
        );
        gz.write_all(&[0; 1024]).unwrap();
        gz.finish().unwrap();
        for part in [Part::Gzip("binary"), Part::Tar, Part::Package, Part::Node] {
            assert!(
                unpack(&archive, other.path(), part, &mut 1023)
                    .unwrap_err()
                    .to_string()
                    .contains("too large")
            );
            assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn a_zip_brings_only_plain_files_of_the_tool() {
        use zip::write::SimpleFileOptions;
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("archive");
        let unpacked = |name: &str, files: &[&str], link: bool, mut budget: u64| {
            let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
            for file in files {
                zip.start_file(*file, SimpleFileOptions::default()).unwrap();
                zip.write_all(&[0; 1024]).unwrap();
            }
            if link {
                let options = SimpleFileOptions::default();
                zip.add_symlink("tools/link", "/etc/passwd", options)
                    .unwrap();
            }
            zip.finish().unwrap();
            let into = dir.path().join(name);
            fs::create_dir(&into).unwrap();
            let result = unpack(&archive, &into, Part::Zip, &mut budget);
            (into, result.map_err(|e| e.to_string()))
        };
        let (into, result) = unpacked(
            "good",
            &["tools/a/b.dll", "LICENSE", "x.nuspec"],
            false,
            4096,
        );
        result.unwrap();
        assert!(into.join("tools/a/b.dll").is_file() && into.join("LICENSE").is_file());
        assert!(!into.join("x.nuspec").exists());
        let (into, result) = unpacked("large", &["tools/a", "tools/b"], false, 2047);
        assert!(result.unwrap_err().contains("too large"));
        assert_eq!(fs::read_dir(into).unwrap().count(), 0);
        for (name, file) in [("up", "tools/../../out"), ("back", "tools/..\\out")] {
            let error = unpacked(name, &[file], false, 4096).1.unwrap_err();
            assert!(error.contains("outside plain files"), "{error}");
        }
        assert!(unpacked("link", &[], true, 4096).1.is_err());
        assert!(!dir.path().join("out").exists() && !dir.path().join("link/tools/link").exists());
    }
}
