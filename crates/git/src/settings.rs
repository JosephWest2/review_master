//! Configuration is read from raw, size-bounded objects, never a checkout.
use super::*;
use rvw_core::{Mode, OptionSets};
use serde_json::Value;

mod refs;
pub use refs::ProjectRevision;

#[derive(Clone, PartialEq, Eq)]
pub struct Budgets {
    pub timeout_ms: usize,
    pub bytes: usize,
    pub files: usize,
    pub diff_bytes: usize,
    pub diff_lines: usize,
    pub file_bytes: usize,
    pub cache_days: usize,
    pub untracked: usize,
    pub extra_bytes: usize,
    pub stats_files: usize,
    pub batch_bytes: usize,
    pub rename_pairs: usize,
    pub similarity: usize,
}
impl Default for Budgets {
    fn default() -> Self {
        Self {
            timeout_ms: 8000,
            bytes: MAX_BYTES,
            files: MAX_FILES,
            // All that a snapshot holds of a file. The end of 500,000 lines can still be
            // past what a browser draws, and then the page says so (`watchEnd`).
            diff_bytes: MAX_FILE,
            diff_lines: 500_000,
            file_bytes: MAX_FILE,
            cache_days: 30,
            untracked: 1000,
            // A page looks at the working tree every few seconds, and each look keeps a
            // copy of what changed, such as a log.
            extra_bytes: 1 << 20,
            stats_files: 256,
            batch_bytes: 8 << 20,
            rename_pairs: 1_000_000,
            similarity: 50,
        }
    }
}

impl Budgets {
    /// How much Git may say about so many files. A path with its ids and times takes about
    /// 300 bytes in the longest list.
    pub(super) fn listing(&self) -> usize {
        MAX_OUTPUT.max(self.files.saturating_mul(1024))
    }
    pub(super) fn too_many_files(&self) -> anyhow::Error {
        Refusal(format!(
            "This repository has more than {} files and folders. The setting git.files is the limit. A million take about 200 MB of memory.",
            grouped(self.files)
        ))
        .into()
    }
}

fn grouped(n: usize) -> String {
    match n {
        0..1000 => n.to_string(),
        _ => format!("{},{:03}", grouped(n / 1000), n % 1000),
    }
}

#[derive(Clone)]
pub struct Policy {
    pub sets: OptionSets,
    pub rules: Value,
    pub warnings: Vec<Value>,
    pub default_mode: Mode,
    pub require_blocking: bool,
    pub require_read: bool,
    pub blocking_paths: BTreeSet<String>,
}
impl Policy {
    pub(super) fn blocks(&self, head: &Snapshot, base: Option<&Snapshot>) -> bool {
        self.require_blocking || Self::paths_block(&self.blocking_paths, head, base)
    }

    pub(super) fn paths_block(
        paths: &BTreeSet<String>,
        head: &Snapshot,
        base: Option<&Snapshot>,
    ) -> bool {
        if paths.is_empty() {
            return false;
        }
        // Omitted paths cannot establish that a stricter policy doesn't apply.
        if head.omitted_count > 0 || base.is_some_and(|b| b.omitted_count > 0) {
            return true;
        }
        let matches = |path: &str| {
            std::iter::once(path)
                .chain(path.match_indices('/').map(|(i, _)| &path[..i]))
                .any(|p| paths.contains(p))
        };
        // Nor can a file that may have changed.
        head.uncertain.iter().any(|path| matches(path))
            || head.files.iter().any(|(path, e)| {
                matches(path)
                    && (e.unavailable() || base.and_then(|b| b.files.get(path)) != Some(e))
            })
            || base.is_some_and(|b| {
                b.files
                    .keys()
                    .any(|p| !head.files.contains_key(p) && matches(p))
            })
    }
}

pub trait Configuration: Send + Sync {
    fn budgets(&self) -> Budgets;
    fn policy(&self, reader: &Reader) -> rvw_core::Result<Policy>;
}

impl Reader {
    pub fn with_budgets(mut self, budgets: Budgets) -> Self {
        self.timeout = Duration::from_millis(budgets.timeout_ms as u64);
        self.budgets = budgets;
        self
    }

    /// Linked worktrees share the main checkout's path or, for a bare
    /// repository or a submodule, the common Git directory itself. Never
    /// follow that directory's core.worktree here: the place it names can
    /// hold another repository by now. A submodule's checkout is its own scope.
    pub fn settings_scope(&self) -> Result<PathBuf> {
        let Some(repository::Link::Worktree(common)) = &self.link else {
            return Ok(self.root.clone());
        };
        // A bare repository can itself be named .git. Ask Git about the
        // common directory explicitly: a linked checkout always has a tree.
        if common.ends_with(".git")
            && self.operation().text(&[
                "--git-dir",
                common
                    .to_str()
                    .context("Expected a UTF-8 repository path")?,
                "rev-parse",
                "--is-bare-repository",
            ])? == "false"
        {
            return Ok(common
                .parent()
                .context("Missing main working tree")?
                .to_owned());
        }
        Ok(common.clone())
    }

    pub fn project_files(&self, branch: &str) -> Result<ProjectFiles> {
        let mut op = self.operation();
        let names = refs::candidates(branch);
        let mut args = vec![
            "for-each-ref",
            "--format=%(refname) %(objectname) %(symref)",
        ];
        args.extend(names.iter().map(String::as_str));
        let refs = op.text(&args)?;
        let Some((name, id, target)) = names.iter().find_map(|name| {
            refs.lines().find_map(|line| {
                let mut fields = line.split_whitespace();
                (fields.next()? == name).then(|| (name.as_str(), fields.next(), fields.next()))
            })
        }) else {
            return Ok(ProjectFiles::missing(branch));
        };
        op.settings_tree(
            target.unwrap_or(name),
            id.context("Missing default branch commit")?,
        )
    }

    pub fn recorded_project_files(
        &self,
        branch: &str,
        revision: &ProjectRevision,
    ) -> Result<ProjectFiles> {
        match revision {
            ProjectRevision::At { branch, commit } => {
                self.operation().settings_tree(branch, commit)
            }
            ProjectRevision::Missing => Ok(ProjectFiles::missing(branch)),
            ProjectRevision::Unavailable => anyhow::bail!("settings revision unavailable"),
        }
    }
}

impl Operation<'_> {
    fn settings_tree(&mut self, branch: &str, id: &str) -> Result<ProjectFiles> {
        check_id(id)?;
        let mut files = ProjectFiles {
            branch: Some(branch.into()),
            commit: Some(id.into()),
            ..Default::default()
        };
        let paths = [
            ".review-master/config.toml",
            ".review-master/rubric.md",
            ".review-master/guidance.md",
        ];
        let mut args = vec!["ls-tree", "-lz", id, "--"];
        args.extend(paths);
        let listing = match self.git(&args, &[], 4096) {
            Ok(listing) => String::from_utf8(listing)?,
            Err(e) if exhausted(&e) => return Err(e),
            Err(_) => {
                files.unavailable = true;
                files
                    .errors
                    .push((".review-master", "Git could not read the settings tree"));
                return Ok(files);
            }
        };
        files.config = Some(false);
        for entry in listing.split_terminator('\0') {
            let (header, path) = entry.split_once('\t').context("Invalid settings entry")?;
            let path = paths
                .into_iter()
                .find(|p| *p == path)
                .context("Unexpected settings entry")?;
            if path == ".review-master/config.toml" {
                files.config = Some(true);
            }
            let mut fields = header.split_whitespace();
            let mode = fields.next();
            if !matches!(mode, Some("100644" | "100755")) || fields.next() != Some("blob") {
                files.errors.push((
                    path,
                    match mode {
                        Some("120000") => "symlinks are not allowed",
                        Some("040000") => "expected a file, found a directory",
                        _ => "expected a regular file",
                    },
                ));
                continue;
            }
            let id = fields.next().context("Missing settings object")?.to_owned();
            const LIMIT: usize = 256 * 1024;
            if fields
                .next()
                .and_then(|s| s.parse::<usize>().ok())
                .is_some_and(|n| n > LIMIT)
            {
                files.errors.push((path, "file exceeds 256 KiB"));
                continue;
            }
            // Allow room for the batch header even at the exact size limit.
            match self.batch(&[id], "blob", LIMIT + 128) {
                Err(e) if exhausted(&e) => return Err(e),
                Err(_) => {
                    files.unavailable = true;
                    files.errors.push((path, "cannot read Git blob"));
                }
                Ok(mut blobs) => match String::from_utf8(blobs.remove(0)) {
                    Err(_) => files.errors.push((path, "file is not UTF-8")),
                    Ok(text) if text.len() > LIMIT => {
                        files.errors.push((path, "file exceeds 256 KiB"))
                    }
                    Ok(text) => {
                        files.contents.insert(path, text);
                    }
                },
            }
        }
        Ok(files)
    }
}

#[derive(Default)]
pub struct ProjectFiles {
    pub unavailable: bool,
    pub branch: Option<String>,
    pub commit: Option<String>,
    /// None when we could not inspect a tree. A rejected entry is still present.
    pub config: Option<bool>,
    pub contents: BTreeMap<&'static str, String>,
    pub errors: Vec<(&'static str, &'static str)>,
}

impl ProjectFiles {
    fn missing(branch: &str) -> Self {
        let mut files = Self::default();
        if !branch.is_empty() {
            files
                .errors
                .push(("repository.default_branch", "configured branch is missing"));
        }
        files
    }
}
