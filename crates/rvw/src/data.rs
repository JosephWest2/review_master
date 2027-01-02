use std::{
    fs::{self, DirBuilder, File},
    io::{self, Write},
    os::fd::AsFd,
    os::unix::{
        fs::{DirBuilderExt, MetadataExt, PermissionsExt},
        net::SocketAddr,
    },
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use rvw_server::Error;
use tempfile::NamedTempFile;

/// Say which file could not be used and what to do.
pub fn using<T>(action: &str, path: &Path, result: io::Result<T>) -> Result<T> {
    result.map_err(|e| Error::file(action, path, &e).into())
}

pub fn directory() -> Result<PathBuf> {
    let base = dirs::data_local_dir().context("cannot locate the user data directory")?;
    using("create", &base, fs::create_dir_all(&base))?;
    let path = base.join("review-master");
    if let Err(error) = DirBuilder::new().mode(0o700).create(&path)
        && error.kind() != io::ErrorKind::AlreadyExists
    {
        return using("create", &path, Err(error));
    }
    // Never chmod a target selected by a symlink.
    let metadata = fs::symlink_metadata(&path)?;
    ensure!(
        metadata.is_dir() && metadata.uid() == rustix::process::geteuid().as_raw(),
        "expected a user-owned directory at {} (no symlinks)",
        path.display()
    );
    if metadata.mode() & 0o777 != 0o700 {
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
    }
    SocketAddr::from_pathname(path.join("daemon.sock"))
        .context("data directory path is too long for daemon.sock, use a shorter data path")?;
    Ok(path)
}

pub fn startup_lock(dir: &Path) -> Result<File> {
    lock(dir, "startup.lock")
}

pub fn lock(dir: &Path, name: &str) -> Result<File> {
    let path = dir.join(name);
    let mut options = File::options();
    options.create(true).truncate(false).write(true);
    let lock = using("open", &path, options.open(&path))?;
    lock.lock()?;
    Ok(lock)
}

// Only the launcher may bypass lock acquisition. Take ownership of its
// duplicate so the same drop releases our share in both serving modes.
pub fn inherited_lock(dir: &Path) -> Result<File> {
    let lock = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    rustix::stdio::dup2_stdin(File::open("/dev/null")?)?;
    let actual = lock.metadata()?;
    let expected = fs::metadata(dir.join("startup.lock"))?;
    ensure!(
        actual.dev() == expected.dev() && actual.ino() == expected.ino(),
        "missing startup lock from launcher"
    );
    Ok(lock)
}

pub fn ensure_token(dir: &Path) -> Result<()> {
    let path = dir.join("token");
    if !path.try_exists()? {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes)?;
        // Publish a complete, private token even if the first command is interrupted.
        let write = || {
            let mut file = NamedTempFile::new_in(dir)?;
            for byte in bytes {
                write!(file, "{byte:02x}")?;
            }
            file.as_file().sync_all()?;
            file.persist_noclobber(&path).map_err(|e| e.error)
        };
        using("create", &path, write())?;
    }
    let metadata = fs::symlink_metadata(&path)?;
    ensure!(
        metadata.is_file() && metadata.uid() == rustix::process::geteuid().as_raw(),
        "expected a regular, user-owned token at {}",
        path.display()
    );
    ensure!(
        metadata.mode() & 0o077 == 0,
        "token at {} is accessible to others. Remove it to generate a new token or restore permissions with chmod 600",
        path.display()
    );
    let token = using("read", &path, fs::read(&path))?;
    ensure!(
        token.len() == 64 && token.iter().all(u8::is_ascii_hexdigit),
        "invalid token at {}. Remove it to generate a new token",
        path.display()
    );
    Ok(())
}

pub fn config_dir() -> Result<PathBuf> {
    Ok(dirs::config_dir()
        .context("Cannot locate the configuration directory")?
        .join("review-master"))
}

pub fn settings() -> rvw_server::settings::Snapshot {
    config_dir()
        .ok()
        .and_then(|dir| rvw_server::settings::Snapshot::read(&dir).ok())
        .unwrap_or_default()
}
