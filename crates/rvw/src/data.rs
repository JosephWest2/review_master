use std::{
    fs::{self, DirBuilder, File},
    io::Write,
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use tempfile::NamedTempFile;

pub fn directory() -> Result<PathBuf> {
    let path = dirs::data_local_dir()
        .context("cannot locate the user data directory")?
        .join("review-master");
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&path)?;
    let metadata = fs::symlink_metadata(&path)?;
    ensure!(
        metadata.is_dir() && metadata.uid() == rustix::process::geteuid().as_raw(),
        "expected a user-owned directory at {}",
        path.display()
    );
    if metadata.mode() & 0o077 != 0 {
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(path)
}

pub fn startup_lock(dir: &Path) -> Result<File> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("startup.lock"))?;
    lock.lock()?;
    Ok(lock)
}

pub fn ensure_token(dir: &Path) -> Result<()> {
    let path = dir.join("token");
    if !path.try_exists()? {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes)?;
        // Publish a complete, private token even if the first command is interrupted.
        let mut file = NamedTempFile::new_in(dir)?;
        for byte in bytes {
            write!(file, "{byte:02x}")?;
        }
        file.persist_noclobber(&path)?;
    }
    let metadata = fs::symlink_metadata(&path)?;
    ensure!(
        metadata.is_file()
            && metadata.uid() == rustix::process::geteuid().as_raw()
            && metadata.mode() & 0o077 == 0,
        "expected a private, user-owned token at {}",
        path.display()
    );
    Ok(())
}
