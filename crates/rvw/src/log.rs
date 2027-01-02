//! Capture detached stderr, including panics, without imposing a file size
//! limit on the daemon's other writes.
use std::{
    fs::File,
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    thread,
};

const LIMIT: u64 = 1024 * 1024;

pub fn open(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.create(true).append(true).mode(0o600).open(path)
}

pub struct Log(thread::JoinHandle<io::Result<()>>);

impl Log {
    pub fn start(dir: &Path) -> io::Result<Self> {
        let file = open(&dir.join("daemon.log"))?;
        let (reader, writer) = io::pipe()?;
        rustix::stdio::dup2_stderr(writer)?;
        Ok(Self(thread::spawn(move || drain(reader, file))))
    }

    pub fn finish(self) -> io::Result<()> {
        // Closing the pipe lets the worker flush even a short-lived startup error.
        rustix::stdio::dup2_stderr(File::options().write(true).open("/dev/null")?)?;
        self.0
            .join()
            .map_err(|_| io::Error::other("log worker panicked"))?
    }
}

fn drain(mut reader: impl Read, mut file: File) -> io::Result<()> {
    let mut size = file.metadata()?.len();
    let mut buf = [0; 8192];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        if size + n as u64 > LIMIT {
            file.set_len(0)?;
            size = 0;
        }
        file.write_all(&buf[..n])?;
        size += n as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_is_bounded_and_keeps_the_latest_error() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("daemon.log");
        let file = File::options().create(true).append(true).open(&path)?;
        file.set_len(LIMIT)?;
        drain(&b"last error"[..], file)?;
        assert_eq!(std::fs::read(path)?, b"last error");
        Ok(())
    }
}
