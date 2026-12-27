//! Files that come with a project can be links to endless ones, or name the
//! same thing in thousands of ways. One request reads them within one budget.
use super::python::Environment;
use std::{
    collections::HashMap,
    fs,
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    rc::Rc,
    time::Instant,
};

/// The most bytes of a file that a person or a package manager writes.
pub(super) const MANIFEST: u64 = 1 << 20;
/// The most bytes of one that an installer or Cargo writes.
pub(super) const INSTALLED: u64 = 16 << 20;

/// What one request may read in all.
const ALL: u64 = 512 << 20;
/// Where that is spent in time alone. A name can lead through links that take
/// the disk a thousand times as long as another.
const MICROSECONDS: u64 = 10_000_000;

pub(super) struct Reads {
    pub left: u64,
    /// How much of the budget is used, and waiting for the disk took.
    used: u64,
    waited: u64,
    /// The first that was not read because of a limit.
    pub over: Option<PathBuf>,
    /// Projects share them, and a large one takes a while.
    pub environments: HashMap<PathBuf, Option<Rc<Environment>>>,
}

impl Default for Reads {
    fn default() -> Self {
        Self {
            left: ALL,
            used: 0,
            waited: 0,
            over: None,
            environments: HashMap::new(),
        }
    }
}

impl Reads {
    /// Take this much of the budget for work on a path, if it is there.
    pub fn spend(&mut self, path: &Path, bytes: u64) -> bool {
        let left = self.left.checked_sub(bytes);
        self.left = left.unwrap_or(0);
        self.used += bytes;
        if left.is_none() {
            self.over.get_or_insert_with(|| path.into());
        }
        left.is_some()
    }

    /// Ask the disk about a path, for the time that takes.
    pub fn ask<T>(&mut self, path: &Path, ask: impl FnOnce() -> Option<T>) -> Option<T> {
        if !self.spend(path, 1) {
            return None;
        }
        let start = Instant::now();
        let found = ask();
        let time = start.elapsed().as_nanos() as u64;
        let time = time * (ALL / MICROSECONDS) / 1000;
        self.waited += time;
        self.spend(path, time);
        found
    }

    /// Whether time was the limit. Later the same files can be fast.
    pub fn slow(&self) -> bool {
        self.left == 0 && self.waited > self.used / 2
    }

    pub fn metadata(&mut self, path: &Path) -> Option<fs::Metadata> {
        self.ask(path, || path.metadata().ok())
    }

    /// An ordinary file, once links are followed. Its size is only known at
    /// its end, as for those in /proc.
    pub fn read(&mut self, path: &Path, most: u64) -> Option<Vec<u8>> {
        let found = self.metadata(path).filter(|m| !m.is_dir())?;
        let bytes = self.ask(path, || {
            let mut open = fs::File::options();
            open.read(true).custom_flags(libc::O_NONBLOCK);
            // Opening something else can have an effect.
            let file = found.is_file().then(|| open.open(path).ok())??;
            let mut bytes = vec![];
            let ordinary = file.metadata().is_ok_and(|m| m.is_file());
            let read = file.take(most + 1).read_to_end(&mut bytes);
            (ordinary && read.is_ok() && bytes.len() as u64 <= most).then_some(bytes)
        });
        if let Some(bytes) = bytes
            && self.spend(path, bytes.len() as u64)
        {
            return Some(bytes);
        }
        self.over.get_or_insert_with(|| path.into());
        None
    }

    /// As text. The metadata of older packages can have another encoding.
    pub fn text(&mut self, path: &Path, most: u64) -> Option<String> {
        let bytes = self.read(path, most)?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// What is in a directory, by name.
    pub fn list(&mut self, directory: &Path) -> Vec<PathBuf> {
        let entries = self.ask(directory, || fs::read_dir(directory).ok());
        let mut found = vec![];
        for entry in entries.into_iter().flatten().flatten() {
            if !self.spend(directory, 256) {
                break;
            }
            found.push(entry.path());
        }
        found.sort();
        found
    }
}
