//! Optional, immutable navigation data. Only explicit agent/CLI calls import a
//! file. The reader opens the resulting lookup tables for the exact saved tree.
mod display;
mod dotnet;
mod import;
mod inputs;
mod packages;
mod unused;
pub(crate) use inputs::{Built, CHANGED, Inputs};
pub(crate) use packages::navigation;
pub(crate) use unused::{builds, built, remove_unused, repositories, size};
#[cfg(test)]
mod tests;
mod wire;
use crate::indexing::{Configs, inside, parent};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OpenFlags, params};
use rvw_git::{Reader, Snapshot};
use rvw_intelligence::navigation::{Answer, Badge, Index, Kind, Link, Location, Span};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const LIMIT: usize = 64;

// The slot of a new index. The commit in its name proves to remove_unused where
// it was built. It does not limit which snapshots the index answers for.
pub(crate) fn path(root: &Path, scope: &str, snapshot: &Snapshot) -> PathBuf {
    let commit = snapshot.commit().or(snapshot.checkout()).unwrap_or("");
    root.join("scip")
        .join(format!("{}.sqlite", name(scope, commit, snapshot.tree())))
}

fn name(scope: &str, commit: &str, tree: &str) -> String {
    let mut key = blake3::Hasher::new();
    for part in [scope, "\0", commit, "\0", tree] {
        key.update(part.as_bytes());
    }
    format!("v1-{}", key.finalize().to_hex())
}

fn producer(tool: &str) -> &'static str {
    crate::indexing::RECIPES
        .iter()
        .find(|r| r.indexer == tool)
        .map_or(crate::indexing::PREBUILT, |r| r.language)
}

pub(crate) const LIMITS: [(&str, usize, usize, &str); 4] = [
    (
        "index.max_bytes",
        256 << 20,
        384 << 20,
        "Maximum bytes in one SCIP file.",
    ),
    (
        "index.max_documents",
        100_000,
        125_000,
        "Maximum documents in one SCIP index.",
    ),
    (
        "index.max_symbols",
        500_000,
        750_000,
        "Maximum symbol records and distinct identities in one SCIP index.",
    ),
    (
        "index.max_occurrences",
        3_000_000,
        4_000_000,
        "Maximum occurrences in one SCIP index.",
    ),
];

struct Limit {
    key: &'static str,
    value: usize,
    ceiling: usize,
    /// The most that was counted so far.
    reached: Cell<u64>,
}

impl Limit {
    /// Beyond the setting the import goes on, to find what all of them need.
    fn count(&self, count: u64) -> Result<()> {
        self.reached.set(count.max(self.reached.get()));
        let Self { key, ceiling, .. } = self;
        ensure!(
            count <= *ceiling as u64,
            "SCIP reached {count}, exceeding the maximum {key}={ceiling}. Index a narrower scope."
        );
        Ok(())
    }
}

/// Call this when everything is counted.
fn within(limits: &[Limit; 4]) -> Result<()> {
    let over = limits.iter().filter(|l| l.reached.get() > l.value as u64);
    let over: Vec<_> = over
        .map(|l| format!("{}={} (now {})", l.key, l.reached.get(), l.value))
        .collect();
    ensure!(
        over.is_empty(),
        "This index is over its limits. It needs {}. Raise the settings to at least that, or index a narrower scope.",
        over.join(" and ")
    );
    Ok(())
}

// SQLite's page limit is connection-local. Keep the same connection through
// publication and verification. Reserve room for other work on this volume.
fn output<T>(
    conn: &mut Connection,
    free: u64,
    write: impl FnOnce(&mut Connection) -> Result<T>,
) -> Result<T> {
    let page: u64 = conn.query_row("PRAGMA page_size", [], |r| r.get(0))?;
    let pages = free.saturating_sub(128 << 20).min(768 << 20) / page;
    ensure!(
        pages > 0,
        "SCIP found {free} free bytes. Free more than 128 MiB for the index."
    );
    conn.pragma_update(None, "max_page_count", pages)?;
    write(conn).map_err(|e| {
        let code = e
            .downcast_ref::<rusqlite::Error>()
            .and_then(|e| e.sqlite_error_code());
        if code == Some(rusqlite::ErrorCode::DiskFull) {
            return e.context(format!(
                "SCIP needs more than the available space or its {pages} pages of {page} bytes. \
                 Free space or index a narrower scope."
            ));
        }
        e
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn change(
    root: &Path,
    scope: &str,
    reader: &Reader,
    snapshot: &Snapshot,
    file: Option<&Path>,
    inputs: Option<&Inputs>,
    (language, project): (Option<&str>, Option<&str>),
    settings: &crate::settings::Snapshot,
) -> Result<Value> {
    ensure!(
        !snapshot.tree().is_empty() && !snapshot.incomplete(),
        "SCIP needs a complete saved Git tree{}",
        match snapshot.omitted().iter().find(|p| !p.ends_with('/')) {
            Some(path) => format!(
                ". This one lacks {}. Rename, ignore or commit such files, then try again.",
                format_args!("{path:?}")
            ),
            None => String::new(),
        }
    );
    let existing: Vec<_> = stored(root, scope, snapshot)
        .into_iter()
        .filter_map(|p| Database::read(p, snapshot, None))
        .collect();
    let target = path(root, scope, snapshot);
    let mut result =
        json!({"commit":snapshot.commit().unwrap_or("WORKTREE"),"tree":snapshot.tree()});
    if let Some(input) = file {
        let dir = target.parent().unwrap();
        fs::create_dir_all(dir)?;
        let tmp = tempfile::NamedTempFile::new_in(dir)?;
        if let Some(inputs) = inputs {
            inputs.check_saved(snapshot)?;
        }
        let space = rustix::fs::fstatvfs(tmp.as_file())?;
        let free = space.f_bavail.saturating_mul(space.f_frsize);
        let target = output(&mut Connection::open(tmp.path())?, free, |conn| {
            let limits = LIMITS.map(|(key, _, ceiling, _)| Limit {
                key,
                value: settings.number(key),
                ceiling,
                reached: Cell::default(),
            });
            let project = inputs.map_or(".", |i| i.built.project.as_str());
            let place = (Path::new(scope), project);
            let built = inputs.is_some();
            let stats = import::compile(input, place, built, reader, snapshot, conn, &limits)?;
            let language = inputs
                .map(|i| i.built.language.as_str())
                .or(language)
                .unwrap_or_else(|| producer(&stats.tool));
            result["language"] = json!(language);
            result["project"] = json!(project);
            // Keep replacing an older, unsuffixed publication in its original slot.
            // One attached by hand to another commit stays.
            let slot = target.with_extension("");
            let own = |path: &Path| path.to_string_lossy().starts_with(&*slot.to_string_lossy());
            let target = existing
                .iter()
                .filter(|db| db.built.is_some() || own(&db.path))
                .find(|db| db.language == language && db.project() == project)
                .map(|db| db.path.clone())
                .unwrap_or_else(|| {
                    if project != "." {
                        let name = blake3::hash(project.as_bytes());
                        target
                            .with_extension("projects")
                            .join(format!("{language}-{name}.sqlite"))
                    } else if target.exists() {
                        target.with_extension(format!("{language}.sqlite"))
                    } else {
                        target
                    }
                });
            result["documents"] = json!(stats.documents);
            result["occurrences"] = json!(stats.occurrences);
            result["tool"] = json!(stats.tool);
            // Each is "path: reason". Ten show the pattern; the count is exact.
            result["skipped"] = json!(stats.skipped.len());
            result["skipped_files"] = json!(stats.skipped.iter().take(10).collect::<Vec<_>>());
            if !stats.misplaced.is_empty() {
                result["misplaced"] = json!(stats.misplaced);
            }
            // Save the report with the index. Publishing both takes one rename.
            conn.execute(
                "CREATE TABLE publication AS SELECT ? AS repo, ? AS report",
                params![scope, result.to_string()],
            )?;
            if let Some(inputs) = inputs {
                let now = reader.snapshot("WORKTREE")?;
                inputs::same(snapshot.files(), now.files())?;
                inputs.verify(Path::new(scope), reader, snapshot, &stats.paths, conn)?;
            }
            Ok(target)
        })?;
        tmp.as_file().sync_all()?;
        fs::create_dir_all(target.parent().unwrap())?;
        if let Some(inputs) = inputs {
            inputs.transfer.attach(tmp, &target)?;
        } else {
            tmp.persist(target)?;
        }
    } else {
        let mut removed = false;
        for db in existing {
            if language.is_none_or(|l| l == db.language)
                && project.is_none_or(|p| p == db.project())
            {
                fs::remove_file(db.path)?;
                removed = true;
            }
        }
        result["removed"] = json!(removed);
    }
    Ok(result)
}

/// The files of all indexes for this tree in this repository, the newest first.
/// Another tree never matches, as an import outside a file can change its names.
fn stored(root: &Path, scope: &str, snapshot: &Snapshot) -> Vec<PathBuf> {
    // The oldest indexes record no tree. They have only their name.
    let base = path(root, scope, snapshot);
    let languages = crate::indexing::RECIPES.iter().map(|r| r.language);
    let mut found: Vec<_> = languages
        .chain([crate::indexing::PREBUILT])
        .map(|l| base.with_extension(format!("{l}.sqlite")))
        .chain(project_files(&base.with_extension("projects")))
        .collect();
    found.insert(0, base);
    let named: std::collections::HashSet<_> = found.iter().cloned().collect();
    let same = |path: &PathBuf| {
        !named.contains(path)
            && unused::origin(path)
                .is_some_and(|(repo, tree)| repo == scope && tree == snapshot.tree())
    };
    found.extend(unused::files(root).filter(same));
    let written = |path: &PathBuf| fs::metadata(path).and_then(|m| m.modified()).ok();
    found.sort_by_cached_key(|path| std::cmp::Reverse(written(path)));
    found
}

fn project_files(directory: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(directory).into_iter().flatten().flatten();
    let mut files: Vec<_> = entries.map(|e| e.path()).collect();
    files.sort();
    files
}

pub(crate) struct Database {
    // The identity travels with the immutable file, so an idle cache eviction
    // or a daemon restart cannot invalidate a continuation on its own.
    pub(crate) id: String,
    pub(crate) stale: std::sync::atomic::AtomicBool,
    path: PathBuf,
    pub(crate) language: String,
    extra: Option<HashMap<String, String>>,
    pub(crate) built: Option<inputs::Built>,
    reader: Mutex<ReaderState>,
    /// What the indexes of other modules said about names without a definition
    /// here, while the same ones answer. Reading them again takes as long as the
    /// whole file. Locked before a reader, never while one is.
    others: Mutex<(Vec<String>, Others)>,
    /// The path, whether it changed, whether it was too large to index and
    /// whether it is left to the parser because of its configuration or
    /// because no name in it has an answer here.
    paths: Vec<(String, bool, bool, bool)>,
    /// It does not say which configurations it used, and that matters here.
    outdated: bool,
}

// An open file can be read repeatedly as the parser catches up or a
// continuation arrives. Keep just its decoded records, never a whole index.
/// The place of the index in the list, and the symbol there.
type Other = (usize, Arc<Symbol>);
/// By the number of a name here. None if no other index defines it.
type Others = HashMap<usize, Option<Other>>;

struct ReaderState {
    conn: Connection,
    descriptions: String,
    ambiguous: HashSet<usize>,
    /// Whether scip-go made it, whose names of packages are read.
    go: bool,
    /// The saved packages that a name leads to for certain, each with its version
    /// and directory.
    packages: HashMap<String, Vec<(String, String)>>,
    last: Option<(String, Arc<Contents>)>,
}

struct Site {
    span: Span,
    sym: usize,
    definition: bool,
    note: Option<String>,
}
struct Symbol {
    signature: String,
    help: String,
    origin: String,
    owner: Option<String>,
    fallback: Option<Box<Fallback>>,
    /// The whole name and the directory of its package, if it is certain that
    /// this is saved here, and this index has no definition.
    saved: Option<Box<(String, String)>>,
    /// Another library defines it too, as with a specialization of
    /// std::hash, so one definition here does not have to be the one used.
    elsewhere: bool,
    /// A Go package, which every one of its files defines.
    package: bool,
    definitions: Vec<Definition>,
}
struct Fallback {
    name: String,
    path: String,
    /// It is in another package, in this directory.
    within: Option<String>,
}
struct Definition {
    file: usize,
    span: Span,
    declaration: Option<Box<str>>,
}

pub(crate) struct File<'a> {
    db: &'a Database,
    indexes: &'a [&'a Database],
    data: Arc<Contents>,
    /// Names that the index of another module has the definition of.
    modules: HashMap<usize, Other>,
    /// Places already looked up. Thousands of lists can share the same ones.
    free: RefCell<HashMap<(usize, Span), bool>>,
    /// Another index that holds the file, for names this one lacks.
    rest: Option<Box<File<'a>>>,
}
struct Contents {
    sites: Vec<Site>,
    symbols: HashMap<usize, Arc<Symbol>>,
}

fn span(row: &rusqlite::Row<'_>) -> rusqlite::Result<Span> {
    Ok(Span {
        line: row.get(0)?,
        columns: [row.get(1)?, row.get(2)?],
    })
}

impl Database {
    #[cfg(test)]
    fn open(
        root: &Path,
        scope: &str,
        snapshot: &Snapshot,
        other: Option<&Snapshot>,
    ) -> Option<Self> {
        Self::all(root, scope, snapshot, other).into_iter().next()
    }

    pub(crate) fn all(
        root: &Path,
        scope: &str,
        snapshot: &Snapshot,
        other: Option<&Snapshot>,
    ) -> Vec<Self> {
        let mut all: Vec<Self> = vec![];
        for path in stored(root, scope, snapshot) {
            if let Some(db) = Self::read(path, snapshot, other)
                && !all
                    .iter()
                    .any(|a| a.language == db.language && a.project() == db.project())
            {
                all.push(db);
            }
        }
        let typescript = |db: &Self| {
            db.built
                .as_ref()
                .is_some_and(|b| b.language == "typescript")
        };
        if all.iter().any(typescript) {
            let configs = Configs::new(snapshot);
            all.iter_mut()
                .for_each(|db| db.yield_files(scope, &configs));
        }
        all
    }

    /// Leave files to the parser, or to another index, when this one was
    /// built without the configuration closest to them. Other options can
    /// resolve their names to other files.
    fn yield_files(&mut self, scope: &str, configs: &Configs) {
        let mine = configs.nearest(self.project());
        let Some(built) = self.built.as_ref().filter(|b| b.language == "typescript") else {
            return;
        };
        let used = &built.resolution;
        let scope = Path::new(scope);
        let other = |directory: &str| {
            let closest = configs.nearest(directory);
            closest != mine
                && closest.is_some_and(|c| {
                    let configured = used.configured.as_ref();
                    !configured.is_some_and(|dirs| dirs.contains(&scope.join(c)))
                })
        };
        let mut last: Option<(String, bool)> = None;
        for (path, _, _, yielded) in &mut self.paths {
            let directory = parent(path).unwrap_or(".");
            if last.as_ref().is_none_or(|(d, _)| d != directory) {
                last = Some((directory.into(), other(directory)));
            }
            if last.as_ref().is_some_and(|(_, other)| *other) {
                *yielded = true;
                self.outdated |= used.configured.is_none();
            } else if !used.elsewhere.is_empty() && used.elsewhere.contains(&scope.join(&*path)) {
                *yielded = true;
            }
        }
    }

    /// The directory it was built in, "." for the root and prebuilt files.
    pub(crate) fn project(&self) -> &str {
        self.built
            .as_ref()
            .map(|b| b.project.as_str())
            .filter(|p| !p.is_empty())
            .unwrap_or(".")
    }

    /// Whether the project of one is in that of the other.
    fn nested(&self, other: &Self) -> bool {
        let (a, b) = (self.project(), other.project());
        self.language == other.language && a != b && (inside(a, b) || inside(b, a))
    }

    /// Whether it was made for what this one around it leaves out.
    fn fills(&self, outer: &Self) -> bool {
        self.built.as_ref().is_some_and(|b| b.automatic)
            && self.nested(outer)
            && inside(self.project(), outer.project())
    }

    /// The go.work it was built with.
    fn workspace(&self) -> Option<&str> {
        let file = self.built.as_ref()?.resolution.settings["GOWORK"].as_str()?;
        (!matches!(file, "" | "off")).then_some(file)
    }

    /// How many files at or below this directory it answers for.
    pub(crate) fn holds(&self, directory: &str) -> usize {
        let paths = self.paths.iter();
        paths
            .filter(|(p, _, skipped, yielded)| !skipped && !yielded && inside(p, directory))
            .count()
    }

    fn read(path: PathBuf, snapshot: &Snapshot, other: Option<&Snapshot>) -> Option<Self> {
        if snapshot.tree().is_empty() || snapshot.incomplete() {
            return None;
        }
        let conn = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .ok()?;
        // Attachments are replaced atomically, never edited in place. Keep
        // one read transaction instead of reopening it for each target.
        // So it can be mapped, which makes thousands of small queries faster.
        conn.execute_batch("PRAGMA mmap_size=1073741824; BEGIN")
            .ok()?;
        // A snapshot may still have its original pre-release attachment.
        // Its first replacement, like all new imports, gets a fresh ID.
        let id = if conn.table_exists(None, "attachment").ok()? {
            conn.query_row("SELECT id FROM attachment", [], |row| row.get(0))
                .ok()?
        } else {
            "legacy".to_owned()
        };
        let paths = conn
            .prepare("SELECT * FROM files ORDER BY id")
            .ok()?
            .query_map([], |row| {
                let name: String = row.get("path")?;
                let changed =
                    other.is_some_and(|b| b.files().get(&name) != snapshot.files().get(&name));
                // Older attachments have no skipped column.
                let skipped = row.get("skipped").unwrap_or(false);
                let parser = row.get("parser").unwrap_or(false);
                Ok((name, changed, skipped, parser))
            })
            .ok()?
            .collect::<rusqlite::Result<Vec<_>>>()
            .ok()?;
        // Older attachments have no package or file evidence. Still check
        // the declaration name, owner and competing definitions in them.
        let source = if conn.column_exists(None, "symbols", "fallback_path").ok()? {
            "fallback_path"
        } else {
            "''"
        };
        let elsewhere = if conn.column_exists(None, "symbols", "elsewhere").ok()? {
            "elsewhere"
        } else {
            "0"
        };
        let key = if conn.table_exists(None, "globals").ok()? {
            "CASE WHEN ?2 THEN (SELECT symbol FROM globals WHERE id=?1) END"
        } else {
            "nullif(?2,?2)"
        };
        let descriptions = format!(
            "SELECT signature,help,origin,owner,name,{source},{elsewhere},{key}
             FROM symbols WHERE id=?1"
        );
        let extra = if conn.table_exists(None, "inputs").ok()? {
            let hashes: String = conn
                .query_row("SELECT hashes FROM inputs", [], |row| row.get(0))
                .ok()?;
            Some(serde_json::from_str(&hashes).ok()?)
        } else {
            None
        };
        let built = conn
            .query_row("SELECT build FROM inputs", [], |row| {
                row.get::<_, String>(0)
            })
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok());
        let mut db = Self {
            path,
            language: String::new(),
            stale: false.into(),
            built,
            extra,
            id,
            reader: Mutex::new(ReaderState {
                conn,
                descriptions,
                ambiguous: Default::default(),
                go: false,
                packages: Default::default(),
                last: None,
            }),
            others: Default::default(),
            paths,
            outdated: false,
        };
        db.language = if let Some(b) = &db.built {
            b.language.clone()
        } else {
            let report = db.report().unwrap_or_default();
            report["language"]
                .as_str()
                .unwrap_or_else(|| producer(report["tool"].as_str().unwrap_or_default()))
                .into()
        };
        db.reader.get_mut().unwrap().go = db.language == "go";
        Some(db)
    }

    // Read the source positions in file order. Fetch documentation and the
    // definition list once per symbol, even for a file with thousands of uses.
    /// Whether the export answers for this file. Uses in other files can
    /// only come from the parser.
    pub(crate) fn covers(&self, path: &str) -> bool {
        self.id(path)
            .is_some_and(|i| !self.paths[i].2 && !self.paths[i].3)
    }

    fn id(&self, path: &str) -> Option<usize> {
        let paths = &self.paths;
        paths.binary_search_by(|(p, ..)| p.as_str().cmp(path)).ok()
    }

    pub(crate) fn file(&self, path: &str, line: Option<u32>) -> rusqlite::Result<File<'_>> {
        let mut reader = self.reader.lock().unwrap();
        if let Some((cached, data)) = &reader.last
            && cached == path
        {
            return Ok(File {
                db: self,
                indexes: &[],
                data: data.clone(),
                modules: Default::default(),
                free: Default::default(),
                rest: None,
            });
        }
        let data = Arc::new(reader.load(path, line)?);
        if line.is_none() && data.bytes() <= 8 << 20 {
            reader.last = Some((path.to_owned(), data.clone()));
        }
        Ok(File {
            db: self,
            data,
            modules: Default::default(),
            indexes: &[],
            free: Default::default(),
            rest: None,
        })
    }
}

impl Contents {
    fn bytes(&self) -> usize {
        self.sites.capacity() * size_of::<Site>()
            + self
                .sites
                .iter()
                .filter_map(|s| s.note.as_ref())
                .map(String::capacity)
                .sum::<usize>()
            + self.symbols.capacity() * size_of::<(usize, Arc<Symbol>)>()
            + self.symbols.len() * size_of::<Symbol>()
            + self
                .symbols
                .values()
                .map(|s| {
                    s.signature.capacity()
                        + s.help.capacity()
                        + s.origin.capacity()
                        + s.fallback.as_ref().map_or(0, |f| {
                            size_of::<Fallback>() + f.name.capacity() + f.path.capacity()
                        })
                        + s.saved
                            .as_ref()
                            .map_or(0, |s| s.0.capacity() + s.1.capacity())
                        + s.owner.as_ref().map_or(0, String::capacity)
                        + s.definitions.capacity() * size_of::<Definition>()
                        + s.definitions
                            .iter()
                            .filter_map(|d| d.declaration.as_ref())
                            .map(|s| s.len())
                            .sum::<usize>()
                })
                .sum::<usize>()
    }
}

impl ReaderState {
    fn load(&self, path: &str, line: Option<u32>) -> rusqlite::Result<Contents> {
        let conn = &self.conn;
        let mut sites = Vec::new();
        let mut symbols = HashMap::new();
        let mut query = conn.prepare_cached(
            "SELECT line,col,last,sym,note,word='',def FROM sites
             WHERE file=(SELECT id FROM files WHERE path=?1) AND line BETWEEN ?2 AND ?3
             ORDER BY line,col,last,sym",
        )?;
        let mut rows = query.query(params![path, line.unwrap_or(1), line.unwrap_or(u32::MAX)])?;
        let mut overlap = (0, 0);
        while let Some(row) = rows.next()? {
            let site = Site {
                span: span(row)?,
                sym: row.get(3)?,
                note: row.get(4)?,
                definition: row.get(6)?,
            };
            let (line, [start, end]) = (site.span.line, site.span.columns);
            // The file itself, as the definition of a module.
            if end == 0 {
                continue;
            }
            // Some macros produce multiple different symbols for the same
            // source token. Leave the whole overlapping group to the parser.
            if overlap.0 == line && start <= overlap.1 {
                if sites
                    .last()
                    .is_some_and(|s: &Site| s.span.line == line && s.span.columns[1] >= start)
                {
                    sites.pop();
                }
                overlap.1 = overlap.1.max(end);
                continue;
            }
            overlap = (line, end);
            // A definition on the name of the macro that produces it is only a
            // target for other names.
            if row.get::<_, Option<bool>>(5)? == Some(true) {
                continue;
            }
            // Leave the entire occurrence to the parser, including hover and uses.
            if self.ambiguous.contains(&site.sym) {
                continue;
            }
            if let std::collections::hash_map::Entry::Vacant(e) = symbols.entry(site.sym) {
                e.insert(Arc::new(self.symbol(site.sym)?));
            }
            sites.push(site);
        }
        Ok(Contents { sites, symbols })
    }

    fn symbol(&self, id: usize) -> rusqlite::Result<Symbol> {
        let conn = &self.conn;
        let mut definitions: Vec<_> = conn
            .prepare_cached(
                "SELECT line,col,last,file FROM sites WHERE sym=?1 AND def=1
                 ORDER BY file,line,col LIMIT 65",
            )?
            .query_map([id], |row| {
                Ok(Definition {
                    file: row.get(3)?,
                    span: span(row)?,
                    declaration: None,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        // A symbol-wide signature cannot distinguish overloads. For
        // a list, show the individual lines from the saved files.
        let multiple = definitions.len() > 1;
        for d in definitions.iter_mut().take(LIMIT) {
            if d.span.line == 0 {
                d.span.line = 1;
                d.declaration = Some("Defined in this file · too large to index".into());
            } else if multiple {
                let line = conn
                    .prepare_cached("SELECT preview FROM excerpts WHERE file=?1 AND line=?2")?
                    .query_row(params![d.file, d.span.line], |row| row.get::<_, String>(0))?;
                d.declaration = Some(line.into_boxed_str());
            }
        }
        conn.prepare_cached(&self.descriptions)?.query_row(
            params![id, self.go || definitions.is_empty()],
            |row| {
                let key = row.get_ref(7)?.as_str().ok();
                let missing = key.filter(|_| definitions.is_empty());
                // Only a missing declaration can use a parser target. NULL marks
                // a dependency, even when the name matches. It can still be a
                // package that is saved here.
                let path: Option<String> = row.get(5)?;
                let saved = missing.and_then(|key| {
                    // Without a NULL the index holds code of this very package.
                    // scip-python says that of installed packages too.
                    let own = path.is_some() && key.starts_with("rust-analyzer ");
                    let directory = if own { "." } else { self.directory(key)? };
                    // The import of a release is about code from elsewhere.
                    if key.ends_with('/') && packages::vendor(directory).is_some() {
                        return None;
                    }
                    Some(Box::new((key.to_owned(), directory.to_owned())))
                });
                let within = saved.as_ref().filter(|_| path.is_none());
                let within = within.map(|saved| saved.1.clone());
                let fallback = if definitions.is_empty() && (path.is_some() || within.is_some()) {
                    Some(Box::new(Fallback {
                        name: row.get(4)?,
                        path: path.unwrap_or_default(),
                        within,
                    }))
                } else {
                    None
                };
                Ok(Symbol {
                    signature: row.get(0)?,
                    help: row.get(1)?,
                    origin: row.get(2)?,
                    owner: row.get(3)?,
                    fallback,
                    saved,
                    elsewhere: row.get(6)?,
                    package: self.go && key.is_some_and(|key| key.ends_with('/')),
                    definitions,
                })
            },
        )
    }

    /// The whole name of a symbol, if other indexes can have it too.
    fn key(&self, id: usize) -> Option<String> {
        let sql = "SELECT symbol FROM globals WHERE id=?";
        let mut query = self.conn.prepare_cached(sql).ok()?;
        query.query_row([id], |r| r.get(0)).ok()
    }

    fn find(&self, key: &str) -> Option<usize> {
        let sql = "SELECT id FROM globals WHERE symbol=?";
        let mut query = self.conn.prepare_cached(sql).ok()?;
        query.query_row([key], |r| r.get(0)).ok()
    }

    /// The type of a Rust method that has no place here because a macro made it.
    /// A type and its own methods are in one package, so if only one type there
    /// has the name, it is that one.
    fn type_of(&self, method: usize) -> Option<Symbol> {
        let conn = &self.conn;
        let sql = "SELECT symbol FROM globals WHERE id=?";
        let key: String = conn.query_row(sql, [method], |r| r.get(0)).ok()?;
        let (package, _) = display::rust_crate(&key)?;
        let (scope, name) = display::inherent(&key)?;
        let sql = "SELECT id,symbol FROM globals
                   WHERE symbol>=?1 AND symbol<?2 AND substr(symbol,-length(?3))=?3";
        let mut query = conn.prepare_cached(sql).ok()?;
        let named = format!("{name}#");
        let end = format!("{}!", package.trim_end());
        let row = |r: &rusqlite::Row| Ok((r.get::<_, usize>(0)?, r.get::<_, String>(1)?));
        let all = query.query_map([package, &end, &named], row).ok()?;
        let all: Vec<_> = all.collect::<rusqlite::Result<_>>().ok()?;
        let mut types = all.iter().filter(|(_, symbol)| {
            let before = symbol[..symbol.len() - named.len()].chars().next_back();
            // Not a longer name, nor a variant of an enum.
            before.is_none_or(|c| !c.is_alphanumeric() && !"_#".contains(c))
        });
        let (Some((id, symbol)), None) = (types.next(), types.next()) else {
            return None;
        };
        let found = self.symbol(*id).ok()?;
        (found.definitions.len() == 1 && *symbol == format!("{scope}{named}")).then_some(found)
    }

    /// The directory of the saved package that this name is in.
    fn directory(&self, key: &str) -> Option<&str> {
        let (package, version) = display::identity(key)?;
        let mut saved = self.packages.get(package)?.iter();
        let (_, directory) = saved.find(|(v, _)| v == version)?;
        Some(directory)
    }
}

impl Database {
    fn location(&self, (id, span): (usize, Span)) -> Location<'_> {
        let (path, changed, skipped, _) = &self.paths[id];
        Location {
            path,
            span,
            kind: None,
            signature: None,
            excerpt: None,
            documentation: None,
            documentation_lines: None,
            container: None,
            skipped: *skipped,
            changed: *changed,
        }
    }
}

/// The index that answers for a file: of those that hold it, the one built
/// closest around it. The parser answers where two are equally close. One that
/// a build made only because the index around it leaves out much of a project
/// answers for what that leaves out: the outer one knows more of the code.
pub(crate) fn owner<'a>(indexes: &[&'a Database], path: &str) -> Option<&'a Database> {
    let depth = |db: &Database| match db.project() {
        "." => 1,
        p if inside(path, p) => 1 + p.len(),
        _ => 0,
    };
    let holders = || indexes.iter().copied().filter(|db| db.covers(path));
    let owners = || holders().filter(|db| !holders().any(|outer| db.fills(outer)));
    let closest = owners().map(depth).max()?;
    let mut owners = owners().filter(|db| depth(db) == closest);
    let first = owners.next()?;
    owners.next().is_none().then_some(first)
}

/// Another index that holds this file. Other features can bring code in it, and
/// one built for more projects knows more names.
fn beside<'a>(indexes: &[&'a Database], path: &str, owner: &Database) -> Option<&'a Database> {
    let others = indexes.iter().copied();
    let others = others.filter(|db| db.covers(path) && db.nested(owner));
    others.max_by_key(|db| db.project().len())
}

/// Whether this is the index that answers for the name at a place. It alone
/// lists the place as a use, so that none is missing or there twice.
fn answers(indexes: &[&Database], db: &Database, path: &str, span: Span) -> bool {
    let Some(owner) = owner(indexes, path) else {
        return indexes.is_empty();
    };
    let own = std::ptr::eq(owner, db);
    let other = beside(indexes, path, owner);
    if !other.is_some_and(|other| own || std::ptr::eq(other, db)) {
        return own;
    }
    let file = File::at(indexes, path, Some(span.line));
    let name = file
        .as_ref()
        .and_then(|f| f.name(span.line, span.columns[0]));
    name.map_or(own, |(file, _)| std::ptr::eq(file.db, db))
}

// The partial index for missing definitions covers line=0. Binding a
// bare parameter makes SQLite replan on every run to check whether it
// could use that index. The cast keeps the positive line lookup stable.
const CHECK_TARGET: &str = "SELECT 1 WHERE NOT EXISTS (SELECT 1 FROM sites
    WHERE file=?1 AND line=CAST(?2 AS INTEGER) AND last>=?3 AND col<=?4 AND def=1)";
const SAME_NAME_AT: &str = "SELECT 1 FROM sites
    WHERE file=?1 AND line=CAST(?2 AS INTEGER) AND col=?3 AND last=?4 AND sym=?5";

impl ReaderState {
    /// The symbols that are defined at this place.
    fn defined(&self, file: usize, span: Span) -> Vec<usize> {
        let sql = "SELECT sym FROM sites
            WHERE file=?1 AND line=?2 AND last>=?3 AND col<=?4 AND def=1";
        let [start, end] = span.columns;
        let query = self.conn.prepare_cached(sql).and_then(|mut q| {
            let rows = q.query_map(params![file, span.line, start, end], |r| r.get(0))?;
            rows.collect()
        });
        query.unwrap_or_default()
    }

    /// Whether rust-analyzer has the code of this name under several names, one
    /// for each crate that has the file, and not a definition for each. Uses
    /// are missing then, whichever of the names one asks for.
    fn named_twice(&self, key: &str) -> bool {
        let Some((package, code)) = display::rust_crate(key) else {
            return false;
        };
        let sql = "SELECT symbol,EXISTS (SELECT 1 FROM sites WHERE sym=id AND def=1)
            FROM globals WHERE symbol>?1 AND symbol<?1||char(0x10ffff)
            AND substr(symbol,-length(?2))=?2 AND EXISTS (SELECT 1 FROM sites WHERE sym=id)";
        let mut query = self.conn.prepare_cached(sql).unwrap();
        let names = query.query_map(params![package, code], |r| {
            Ok((r.get::<_, String>(0)?, r.get(1)?))
        });
        let names = names.into_iter().flatten().flatten();
        let names = names.filter(|(name, _)| display::same_code(name, key));
        let defined: Vec<bool> = names.map(|(_, defined)| defined).collect();
        defined.len() > 1 && defined.contains(&false)
    }

    /// The version that this index gave to code of its project, where it says
    /// when that was built and not what the code is. scip-go takes the commit or
    /// a tag, scip-python the commit if pyproject.toml has no version.
    fn version(&self, built: bool, language: &str) -> Option<String> {
        // What a build here defines is always code of its own project. One
        // attached by hand can define code of others.
        built.then_some(())?;
        let sql = "SELECT symbol FROM globals JOIN sites ON sym=id WHERE def=1 LIMIT 1";
        let symbol: String = self.conn.query_row(sql, [], |r| r.get(0)).ok()?;
        let version = display::identity(&symbol)?.1;
        let commit = version.len() >= 40 && version.bytes().all(|b| b.is_ascii_hexdigit());
        (language == "go" || language == "python" && commit).then(|| version.to_owned())
    }
}

impl<'db> File<'db> {
    pub(crate) fn at(indexes: &'db [&'db Database], path: &str, line: Option<u32>) -> Option<Self> {
        let open = |db: &'db Database| {
            let mut file = db.file(path, line).ok()?;
            file.indexes = indexes;
            file.modules = file.modules();
            Some(file)
        };
        let owner = owner(indexes, path)?;
        let mut file = open(owner)?;
        let other = beside(indexes, path, owner);
        file.rest = other.and_then(open).map(Box::new);
        Some(file)
    }

    /// The index with the answer for the name here, and the name in it. That is
    /// the other index where the owner has none, or knows only that it comes
    /// from elsewhere.
    fn name(&self, line: u32, column: u32) -> Option<(&Self, &Site)> {
        let own = self.site(line, column).map(|site| (self, site));
        let Some(rest) = self.rest.as_deref() else {
            return own;
        };
        let rest = rest.site(line, column).map(|site| (rest, site));
        let answer = |name: Option<(&Self, &Site)>| {
            let answer = name.and_then(|(file, site)| file.definition(site))?;
            Some(!matches!(answer, Answer::External { .. }))
        };
        if answer(rest) > answer(own) {
            rest
        } else {
            own
        }
    }

    /// The type of the method here, if that is certain. See [`ReaderState::type_of`].
    pub(crate) fn type_of(&self, line: u32, column: u32) -> Option<serde_json::Value> {
        let (this, site) = self.name(line, column)?;
        let found = this.db.reader.lock().unwrap().type_of(site.sym)?;
        let place = &found.definitions[0];
        Some(serde_json::json!(Location {
            signature: (!found.signature.is_empty()).then_some(&found.signature),
            ..this.db.location((place.file, place.span))
        }))
    }

    /// The definitions in other modules of the repository that have an index,
    /// for names without one in this index.
    fn modules(&self) -> HashMap<usize, Other> {
        let mut found = HashMap::new();
        let symbols = self.data.symbols.iter();
        let mut missing = symbols
            .filter_map(|(sym, symbol)| Some((*sym, symbol.saved.as_deref()?)))
            .peekable();
        if self.db.language != "go" || missing.peek().is_none() {
            return found;
        }
        // The project says which directory a module path stands for.
        let module = |directory: &str| {
            let mut all = self.indexes.iter().copied().enumerate();
            let (i, db) = all.find(|(_, db)| {
                db.built.is_some() && db.language == "go" && db.project() == directory
            })?;
            let version = db.reader.lock().unwrap().version(true, "go")?;
            Some((i, db, version))
        };
        let mut modules = HashMap::new();
        let ids: Vec<_> = self.indexes.iter().map(|db| db.id.clone()).collect();
        // A second request for the file waits here for what the first one finds.
        let mut others = self.db.others.lock().unwrap();
        if others.0 != ids || others.1.len() > 1 << 14 {
            *others = (ids, HashMap::new());
        }
        for (sym, (key, directory)) in missing {
            let module = modules
                .entry(directory)
                .or_insert_with(|| module(directory));
            let Some((i, db, version)) = module else {
                continue;
            };
            let symbol = others.1.entry(sym).or_insert_with(|| {
                let reader = db.reader.lock().unwrap();
                let id = reader.find(&display::with_version(key, version)?)?;
                let symbol = reader.symbol(id).ok()?;
                (!symbol.definitions.is_empty()).then(|| (*i, Arc::new(symbol)))
            });
            if let Some(symbol) = symbol {
                found.insert(sym, symbol.clone());
            }
        }
        found
    }

    /// What is known about a name, and the index that this is from.
    fn symbol(&self, site: &Site) -> (&Database, &Symbol) {
        match self.modules.get(&site.sym) {
            Some((i, symbol)) => (self.indexes[*i], symbol),
            None => (self.db, &self.data.symbols[&site.sym]),
        }
    }

    fn definition<'a>(&'a self, site: &'a Site) -> Option<Answer<'a>> {
        let (db, info) = self.symbol(site);
        let help = site.note.as_deref().unwrap_or(&info.help);
        let documentation = (!help.is_empty()).then_some(help);
        let signature = (!info.signature.is_empty()).then_some(info.signature.as_str());
        match info.definitions.as_slice() {
            [] => (!info.origin.is_empty() || documentation.is_some() || signature.is_some())
                .then_some(Answer::External {
                    origin: &info.origin,
                    saved: info.saved.is_some(),
                    signature,
                    documentation,
                }),
            [place] if !info.elsewhere || site.definition => Some(Answer::Jump {
                badge: Badge::Scip,
                target: Location {
                    signature: place.declaration.as_deref().or(signature),
                    documentation,
                    container: info.owner.as_deref(),
                    ..db.location((place.file, place.span))
                },
            }),
            choices => Some(Answer::Matches {
                badge: Badge::Scip,
                targets: choices
                    .iter()
                    .take(LIMIT)
                    .map(|p| Location {
                        signature: p.declaration.as_deref().or(signature),
                        ..db.location((p.file, p.span))
                    })
                    .collect(),
                truncated: choices.len() > LIMIT || info.elsewhere,
            }),
        }
    }

    pub(crate) fn links(&self) -> Box<dyn Iterator<Item = Link<'_>> + '_> {
        let own = self.data.sites.iter().map(move |site| (self, site));
        let Some(rest) = self.rest.as_deref() else {
            return Box::new(own.filter_map(Self::link));
        };
        let start = |s: &Site| (s.span.line, s.span.columns[0]);
        let inner = rest.data.sites.iter().map(|site| (rest, site));
        let mut sites: Vec<_> = own.chain(inner).collect();
        sites.retain(|(file, site)| {
            let (line, column) = start(site);
            let name = self.name(line, column);
            name.is_some_and(|(answers, _)| std::ptr::eq(answers, *file))
        });
        sites.sort_by_key(|(_, site)| start(site));
        sites.dedup_by(|(_, b), (_, a)| {
            a.span.line == b.span.line && b.span.columns[0] <= a.span.columns[1]
        });
        Box::new(sites.into_iter().filter_map(Self::link))
    }

    fn link<'a>((file, site): (&'a Self, &'a Site)) -> Option<Link<'a>> {
        Some(Link {
            span: site.span,
            answer: file.definition(site)?,
            doc: None,
            incomplete: false,
        })
    }

    /// What the index says about a Go package, if this name is one at a use. The
    /// import above it is the better answer than each file of the package.
    pub(crate) fn package(&self, span: Span) -> Option<&str> {
        if self.db.language != "go" {
            return None;
        }
        let (this, site) = self.name(span.line, span.columns[0])?;
        let (_, symbol) = this.symbol(site);
        (symbol.package && !site.definition).then_some(&symbol.help)
    }

    /// Whether a name without an answer here can still be one that the index has
    /// uses of. scip-dotnet leaves many out.
    pub(crate) fn leaves_out(&self) -> bool {
        self.db.language == "csharp"
    }

    /// The files that use a member of this name to which the index gave no
    /// symbol, if this is such a member. In C# those that name type arguments, or
    /// call an overload that the index cannot tell. Each has its exact uses, which
    /// are not to be listed again.
    pub(crate) fn unnamed(&self, line: u32, column: u32) -> HashMap<&str, HashSet<Span>> {
        let mut found = HashMap::new();
        let Some((this, site)) = self.name(line, column) else {
            return found;
        };
        // "(property) demo: boolean" or "(method) load(): void".
        let signature = &this.data.symbols[&site.sym].signature;
        let (kind, _) = signature.split_once(") ").unwrap_or_default();
        let name = if this.db.language == "csharp" {
            "SELECT name FROM symbols WHERE id=?1 AND EXISTS (
            SELECT 1 FROM sites WHERE sym=?1 AND line=0)"
        } else if !kind.starts_with('(') || matches!(kind, "(parameter" | "(type parameter") {
            return found;
        } else {
            "SELECT name FROM symbols WHERE id=?1 AND NOT EXISTS (
            SELECT 1 FROM globals WHERE id=?1)"
        };
        let name = |conn: &Connection| conn.query_row(name, [site.sym], |r| r.get::<_, String>(0));
        let Ok(name) = name(&this.db.reader.lock().unwrap().conn) else {
            return found;
        };
        for db in this.indexes {
            let reader = db.reader.lock().unwrap();
            let files = reader.conn.prepare("SELECT file FROM unnamed WHERE name=?");
            // Older indexes have no such table.
            let Ok(mut files) = files else { continue };
            let files = files.query_map([&name], |r| r.get::<_, usize>(0));
            found.extend(
                files
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|f| (db.paths[f].0.as_str(), HashSet::new())),
            );
        }
        let conn = &this.db.reader.lock().unwrap().conn;
        if let Ok(mut uses) = conn.prepare("SELECT line,col,last,file FROM sites WHERE sym=?") {
            let uses = uses.query_map([site.sym], |r| Ok((span(r)?, r.get::<_, usize>(3)?)));
            for (span, file) in uses.into_iter().flatten().flatten() {
                if let Some(exact) = found.get_mut(this.db.paths[file].0.as_str()) {
                    exact.insert(span);
                }
            }
        }
        found
    }

    fn site(&self, line: u32, column: u32) -> Option<&Site> {
        let site = self.data.sites.get(
            self.data
                .sites
                .partition_point(|s| (s.span.line, s.span.columns[1]) < (line, column)),
        )?;
        (site.span.line == line && site.span.columns[0] <= column).then_some(site)
    }

    // For a symbol without definitions, any indexed declaration at the
    // proposed destination belongs to a different symbol. An omitted
    // declaration must still agree with the available descriptor fields.
    pub(crate) fn can_define(&self, span: Span, index: &Index, target: &Location<'_>) -> bool {
        let Some((this, site)) = self.name(span.line, span.columns[0]) else {
            return false;
        };
        // Reject namesakes from the symbol we already loaded. A single
        // dependency use can have dozens of parser candidates.
        let symbol = &this.data.symbols[&site.sym];
        let Some(fallback) = &symbol.fallback else {
            return false;
        };
        // The import resolved a file with a slash in front from its package.
        // TypeScript names others from the project it was run in.
        let (file, from) = match fallback.path.strip_prefix('/') {
            Some(file) => (file, "."),
            None => (fallback.path.as_str(), this.db.project()),
        };
        let within = fallback.within.as_deref();
        if within.is_some_and(|directory| !inside(target.path, directory)) {
            return false;
        }
        let module =
            |(key, _): &(String, String)| key.ends_with('/') && display::rust_crate(key).is_some();
        if symbol.saved.as_deref().is_some_and(module) && target.kind != Some(Kind::Module) {
            return false;
        }
        let path = match from {
            "." => Some(target.path),
            project => target
                .path
                .strip_prefix(project)
                .and_then(|p| p.strip_prefix('/')),
        };
        // A file descriptor can be followed by namespace descriptors.
        if symbol.owner.is_some() && symbol.owner.as_deref() != target.container
            || !file.is_empty()
                && !path
                    .and_then(|p| file.strip_prefix(p))
                    .is_some_and(|tail| tail.starts_with('/'))
            || !fallback.name.is_empty()
                && index.target_name(target).map(import::spelling) != Some(fallback.name.as_str())
        {
            return false;
        }
        // The index often misses the declaring file as a whole.
        let Some(file) = this.db.id(target.path) else {
            return true;
        };
        let (line, [start, end]) = (target.span.line, target.span.columns);
        let mut free = this.free.borrow_mut();
        let free = *free
            .entry((file, target.span))
            .or_insert_with(|| this.exists(CHECK_TARGET, params![file, line, start, end]));
        free || symbol.saved.as_ref().is_some_and(|saved| {
            let reader = this.db.reader.lock().unwrap();
            let defined = reader.defined(file, target.span);
            let mut keys = defined.into_iter().filter_map(|id| reader.key(id));
            keys.any(|key| display::same_code(&key, &saved.0))
        })
    }

    /// The one of these that must be it, for a name that Go takes from a `vendor`
    /// directory. The index names its package, and so the directory.
    pub(crate) fn vendored(
        &self,
        span: Span,
        index: &Index,
        targets: &[Location<'_>],
    ) -> Option<usize> {
        let (this, site) = self.name(span.line, span.columns[0])?;
        let (key, module) = this.data.symbols[&site.sym].saved.as_deref()?;
        let vendor = packages::vendor(module)?;
        let package = key.split('`').nth(1)?;
        let own = |t: &Location<'_>| {
            let rest = t.path.strip_prefix(vendor);
            rest.and_then(parent) == Some(package) && self.can_define(span, index, t)
        };
        let mut own = targets.iter().enumerate().filter(|(_, t)| own(t));
        let (at, _) = own.next()?;
        own.next().is_none().then_some(at)
    }

    fn exists(&self, query: &str, params: impl rusqlite::Params) -> bool {
        let conn = &self.db.reader.lock().unwrap().conn;
        let found = conn
            .prepare_cached(query)
            .and_then(|mut q| q.exists(params));
        found.unwrap_or(false)
    }

    /// Whether the index gives a reason to list this target first: it names the
    /// file, or the target is the line that declares this very module. That a
    /// target is not ruled out is no reason.
    pub(crate) fn favors(&self, span: Span, index: &Index, target: &Location<'_>) -> bool {
        let Some((this, site)) = self.name(span.line, span.columns[0]) else {
            return false;
        };
        let fallback = &this.data.symbols[&site.sym].fallback;
        if fallback
            .as_ref()
            .is_some_and(|f| !f.path.is_empty() || f.within.is_some())
        {
            return this.can_define(span, index, target);
        }
        if target.kind != Some(Kind::Module) {
            return false;
        }
        // rust-analyzer links the name in "mod escape;" to the module.
        let (line, [start, end]) = (target.span.line, target.span.columns);
        this.db.id(target.path).is_some_and(|file| {
            this.exists(SAME_NAME_AT, params![file, line, start, end, site.sym])
        })
    }

    // Numeric IDs are private to one export. Only a full global SCIP symbol
    // can link uses in another. Old exports and local symbols stand alone.
    fn uses(&self, site: &Site, offset: usize) -> Option<(Vec<Location<'_>>, usize, bool)> {
        let reader = self.db.reader.lock().ok()?;
        let key = reader.key(site.sym);
        let key = key.filter(|key| display::name(key).is_some_and(|n| n.qualified));
        let version = reader.version(self.db.built.is_some(), &self.db.language);
        let mut incomplete = key.as_ref().is_some_and(|key| reader.named_twice(key));
        drop(reader);
        // Every project of a repository has the same package name there, and most
        // have a Program. It is the same one if it is in the same place.
        let own = key.as_ref().is_some_and(|k| k.starts_with(dotnet::OWN));
        let place = match self.definition(site) {
            Some(Answer::Jump { target, .. }) => Some((target.path.to_owned(), target.span)),
            // A partial class.
            Some(Answer::Matches { targets, .. }) if own => {
                let first = targets.into_iter().next();
                first.map(|target| (target.path.to_owned(), target.span))
            }
            _ => None,
        };
        // A project inside another can have a package name of its own, so that
        // its index calls the same thing otherwise.
        let same = |db: &Database, reader: &ReaderState| {
            let (path, span) = place.as_ref().filter(|_| db.nested(self.db))?;
            match reader.defined(db.id(path)?, *span)[..] {
                [id] => Some(id),
                _ => None,
            }
        };
        let mut targets = vec![];
        let mut count = 0;
        for db in std::iter::once(self.db).chain(
            self.indexes
                .iter()
                .copied()
                .filter(|db| !std::ptr::eq(*db, self.db)),
        ) {
            let reader = db.reader.lock().ok()?;
            let id = if std::ptr::eq(db, self.db) {
                site.sym
            } else {
                let named = key.as_ref().and_then(|key| {
                    if own {
                        let (path, span) = place.as_ref()?;
                        let mut here = reader.defined(db.id(path)?, *span).into_iter();
                        return here.find(|id| reader.key(*id).as_ref() == Some(key));
                    }
                    reader.find(key).or_else(|| {
                        // scip-go gives "." to the other modules of a go.work.
                        // Another workspace can have another module of that path.
                        let work = db.workspace().filter(|w| self.db.workspace() == Some(w));
                        let known =
                            |own: Option<String>| own.into_iter().chain(work.map(|_| ".".into()));
                        let (_, asked) = display::identity(key)?;
                        known(version.clone()).find(|v| v == asked)?;
                        known(reader.version(db.built.is_some(), &db.language))
                            .find_map(|v| reader.find(&display::with_version(key, &v)?))
                    })
                });
                let Some(id) = named.or_else(|| same(db, &reader)) else {
                    continue;
                };
                id
            };
            let missing = "SELECT 1 FROM sites WHERE sym=? AND line=0";
            let mut check = reader.conn.prepare_cached(missing).ok()?;
            incomplete |= check.exists([id]).ok()?;
            let sql = "SELECT line,col,last,file FROM sites
                WHERE sym=?1 AND line>0 AND def=0 ORDER BY file,line,col";
            let mut query = reader.conn.prepare_cached(sql).ok()?;
            let rows = query.query_map([id], |r| Ok((span(r)?, r.get(3)?)));
            let places: Vec<(Span, usize)> = rows.ok()?.collect::<Result<_, _>>().ok()?;
            drop((query, check));
            // The other index of a file is asked with this one unlocked.
            drop(reader);
            for (span, file) in places {
                if targets.len() > LIMIT {
                    break;
                }
                if !answers(self.indexes, db, &db.paths[file].0, span) {
                    continue;
                }
                count += 1;
                if count > offset {
                    let reader = db.reader.lock().ok()?;
                    let sql = "SELECT preview FROM excerpts WHERE file=?1 AND line=?2";
                    let mut preview = reader.conn.prepare_cached(sql).ok()?;
                    let preview = preview.query_row([file, span.line as usize], |r| r.get(0));
                    let preview: String = preview.unwrap_or_default();
                    targets.push(Location {
                        excerpt: Some(preview.into_boxed_str()),
                        ..db.location((file, span))
                    });
                }
            }
        }
        Some((targets, count, incomplete))
    }

    #[cfg(test)]
    fn lookup(
        &self,
        line: u32,
        column: u32,
        uses: bool,
        offset: usize,
    ) -> Option<(Span, Answer<'_>)> {
        self.page(line, column, uses, offset)
            .map(|(span, answer, _, _)| (span, answer))
    }

    pub(crate) fn page(
        &self,
        line: u32,
        column: u32,
        uses: bool,
        offset: usize,
    ) -> Option<(Span, Answer<'_>, usize, bool)> {
        let (this, site) = self.name(line, column)?;
        if !uses {
            return Some((site.span, this.definition(site)?, 0, false));
        }
        // An unverified local id without a definition or documentation
        // does not own the name in the hover stream or the uses list.
        this.definition(site)?;
        let (mut targets, exact, incomplete) = this.uses(site, offset)?;
        let truncated = targets.len() > LIMIT;
        targets.truncate(LIMIT);
        Some((
            site.span,
            Answer::Matches {
                badge: Badge::ScipUses,
                targets,
                truncated,
            },
            exact,
            incomplete,
        ))
    }
}
