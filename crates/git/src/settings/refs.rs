//! Capture the two settings refs without launching Git or opening any objects.
//! Only the files backend is understood here. Never infer "branch missing"
//! from an unreadable ref or an unsupported store.
use super::*;
use rustix::fs::{Mode, OFlags, openat};

#[derive(Clone, Serialize, Deserialize, Default)]
pub enum ProjectRevision {
    At {
        branch: String,
        commit: String,
    },
    Missing,
    #[default]
    Unavailable,
}

pub(super) fn candidates(branch: &str) -> Vec<String> {
    if branch.is_empty() {
        [
            "refs/remotes/origin/HEAD",
            "refs/heads/main",
            "refs/heads/master",
        ]
        .map(String::from)
        .into()
    } else {
        vec![format!("refs/heads/{branch}")]
    }
}

impl Reader {
    /// Settings scopes are canonical main checkouts or bare common directories.
    pub fn project_revisions(&self, before: &str, after: &str) -> Result<[ProjectRevision; 2]> {
        let dot = self.root.join(".git");
        let dir = match &self.link {
            Some(repository::Link::Worktree(_)) => {
                anyhow::bail!("expected a shared settings scope")
            }
            Some(repository::Link::Own(dir)) => dir,
            None if repository_at(&self.root)? == Some(Repository::Checkout) => &dot,
            None => {
                repository::validate_common(&self.root)?;
                &self.root
            }
        };
        ensure!(
            dir.join("HEAD").is_file()
                && dir.join("objects").is_dir()
                && !dir.join("reftable").try_exists()?,
            "unsupported ref storage"
        );
        let mut refs = Refs {
            dir: fs::File::open(dir)?,
            packed: None,
        };
        let first = refs.select(before).unwrap_or_default();
        let second = if before == after {
            first.clone()
        } else {
            refs.select(after).unwrap_or_default()
        };
        Ok([first, second])
    }
}

struct Refs {
    dir: fs::File,
    packed: Option<Vec<u8>>,
}

impl Refs {
    // A symbolic target comes from the repository. Walk only ordinary
    // directories below the Git directory and refuse links and special files.
    fn read(&self, path: &str, limit: usize) -> Result<Option<Vec<u8>>> {
        repository::path_ok(path)?;
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let mut dir = self.dir.try_clone()?;
        let mut parts = path.split('/').peekable();
        while let Some(part) = parts.next() {
            let flags = if parts.peek().is_some() {
                flags | OFlags::DIRECTORY
            } else {
                flags
            };
            match openat(&dir, part, flags, Mode::empty()) {
                Ok(fd) => dir = fd.into(),
                Err(rustix::io::Errno::NOENT) => return Ok(None),
                Err(e) => return Err(e.into()),
            }
        }
        let meta = dir.metadata()?;
        if meta.is_dir() {
            return Ok(None);
        }
        ensure!(
            meta.is_file() && meta.len() <= limit as u64,
            "invalid ref metadata"
        );
        let mut bytes = Vec::new();
        dir.take(limit as u64 + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= limit, "oversized ref metadata");
        Ok(Some(bytes))
    }

    fn packed(&mut self, name: &str) -> Result<Option<String>> {
        if self.packed.is_none() {
            self.packed = Some(self.read("packed-refs", MAX_OUTPUT)?.unwrap_or_default());
        }
        for line in self.packed.as_ref().unwrap().split(|b| *b == b'\n') {
            if let Some(i) = line.iter().position(|b| *b == b' ')
                && &line[i + 1..] == name.as_bytes()
            {
                return Ok(Some(std::str::from_utf8(&line[..i])?.into()));
            }
        }
        Ok(None)
    }

    fn select(&mut self, branch: &str) -> Result<ProjectRevision> {
        'candidate: for mut name in candidates(branch) {
            for _ in 0..5 {
                ensure!(name.starts_with("refs/"), "invalid symbolic target");
                let commit = if let Some(bytes) = self.read(&name, 4096)? {
                    let text = std::str::from_utf8(&bytes)?.trim_end();
                    if let Some(target) = text.strip_prefix("ref:") {
                        name = target.trim_start().into();
                        continue;
                    }
                    text.to_owned()
                } else if let Some(id) = self.packed(&name)? {
                    id
                } else {
                    continue 'candidate;
                };
                check_id(&commit)?;
                return Ok(ProjectRevision::At {
                    branch: name,
                    commit,
                });
            }
            anyhow::bail!("too many symbolic refs");
        }
        Ok(ProjectRevision::Missing)
    }
}
