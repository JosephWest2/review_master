//! A build that writes beside its sources gets a private copy of the saved files,
//! so that the checkout stays as it is.
use super::*;
use crate::scip::Inputs;
use anyhow::{Context, Result, ensure};
use rvw_git::Reader;
use std::{
    ffi::{OsStr, OsString},
    fs,
    os::unix::fs::{PermissionsExt, symlink},
};

/// The saved files and ignored build inputs, as they are on disk. Removed
/// when dropped, or by the next build if the daemon was killed.
pub(super) struct Copy {
    pub root: PathBuf,
    /// The project in it.
    pub directory: PathBuf,
    pub names: Names,
    /// Links that work in the checkout and not here.
    pub broken: Vec<String>,
    _directory: tempfile::TempDir,
    _lock: fs::File,
}

/// Paths in the copy, each with what the repository calls it.
#[derive(Clone)]
pub(super) struct Names(Vec<(String, String)>);

impl Names {
    pub fn shown(&self, text: &str) -> String {
        let names = self.0.iter();
        names.fold(text.to_owned(), |t, (copy, own)| t.replace(copy, own))
    }
}

pub(super) fn spaced(path: &Path) -> bool {
    path.to_string_lossy().contains(char::is_whitespace)
}

fn unspaced(name: &OsStr) -> OsString {
    if !spaced(Path::new(name)) {
        return name.into();
    }
    let name = name.to_string_lossy();
    name.replace(char::is_whitespace, "_").into()
}

/// Where a link leads after every link on the way, relative to `root`, and
/// whether the way stays inside it. None if it ends outside. What does not
/// exist yet keeps its name.
fn inside(root: &Path, link: &str) -> Option<(PathBuf, bool)> {
    let parts = |path: &Path| -> Vec<PathBuf> {
        let parts = path.components().rev();
        parts.map(|c| c.as_os_str().into()).collect()
    };
    let (mut at, mut left) = (root.to_owned(), parts(Path::new(link)));
    let (mut followed, mut stays) = (0, true);
    while let Some(part) = left.pop() {
        if part == Path::new(".") {
            continue;
        }
        if part == Path::new("..") {
            at.pop();
            stays &= at.starts_with(root);
            continue;
        }
        at.push(part);
        if let Ok(target) = fs::read_link(&at) {
            followed += 1;
            if followed > 40 {
                return None;
            }
            at.pop();
            left.extend(parts(&target));
        }
        stays &= at.starts_with(root);
    }
    Some((at.strip_prefix(root).ok()?.into(), stays))
}

pub(super) fn copy(
    reader: &Reader,
    from: &Path,
    inputs: &Inputs,
    home: &Path,
    transfer: &Transfer,
) -> Result<Copy> {
    let from = &from.canonicalize()?;
    let (work, lock) = install::staging(home)?;
    // A build without a name of its own takes the directory's.
    let name = from.file_name().map_or("source".into(), unspaced);
    let root = work.path().join("source").join(name);
    // Version plugins ask Git for a commit or tag. Without a history they
    // see a directory that is not a repository, which most accept.
    if reader.clone_history(&root).is_err() {
        let _ = fs::remove_dir_all(&root);
    }
    let (mut links, mut broken) = (vec![], vec![]);
    for (name, mode) in inputs.files() {
        ensure!(!transfer.cancelled(), "Build cancelled");
        let (source, to) = (from.join(name), root.join(name));
        // Submodule files are listed as ignored inputs. A sparse checkout
        // leaves out the rest.
        if mode == Some(0o160000) || source.symlink_metadata().is_err() {
            continue;
        }
        let context = || format!("Cannot copy {name} for the build");
        fs::create_dir_all(to.parent().unwrap()).with_context(context)?;
        if mode == Some(0o120000) {
            if source.exists() {
                broken.push(name.clone());
            }
            if let Some((target, stays)) = inside(from, name) {
                let text = fs::read_link(source).with_context(context)?;
                // Any other text could lead back to the checkout.
                let text = if stays { text } else { root.join(&target) };
                links.push((text, target, to));
            }
            continue;
        }
        let mut source = Reader::index_input(from, name).with_context(context)?;
        let mut target = fs::File::create_new(to).with_context(context)?;
        std::io::copy(&mut source, &mut target).with_context(context)?;
        let mode = source.metadata()?.permissions().mode();
        target.set_permissions(fs::Permissions::from_mode(mode | 0o600))?;
    }
    // Last, so that no copied file can follow one.
    for (text, target, to) in links {
        if from.join(&target).is_dir() {
            fs::create_dir_all(root.join(target))?;
        }
        symlink(text, to)?;
    }
    broken.retain(|name| !root.join(name).exists());
    // The project's directory is one of the options split at spaces. Its own
    // name still leads to it.
    let mut names = vec![(format!("{}/", root.display()), String::new())];
    let (mut directory, mut own) = (root.clone(), PathBuf::new());
    for part in Path::new(&inputs.built.project).components() {
        own.push(part);
        directory.push(part);
        if spaced(Path::new(&part)) {
            let old = directory.clone();
            let mut name = unspaced(part.as_os_str());
            while directory.symlink_metadata().is_ok() {
                directory.set_file_name(&name);
                name.push("_");
            }
            fs::rename(&old, &directory)?;
            symlink(&directory, old)?;
            let copied = format!("{}/", directory.display());
            names.insert(0, (copied, format!("{}/", own.display())));
        }
    }
    Ok(Copy {
        root,
        directory: directory.components().collect(),
        names: Names(names),
        broken,
        _directory: work,
        _lock: lock,
    })
}

/// The directory that holds a copy, for what the build needs beside it.
pub(super) fn work(root: &Path) -> &Path {
    root.ancestors().nth(2).unwrap()
}
