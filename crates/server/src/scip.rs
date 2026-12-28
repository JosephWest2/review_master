//! Optional, immutable navigation data. Only explicit agent/CLI calls import a
//! file. The reader opens the resulting lookup tables for the exact saved tree.
mod display;
mod import;
mod inputs;
mod packages;
mod unused;
pub(crate) use inputs::{Built, Inputs};
pub(crate) use packages::navigation;
pub(crate) use unused::{built, remove_unused, repositories};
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
        !snapshot.tree().is_empty() && snapshot.omitted_count() == 0,
        "SCIP needs a complete saved Git tree"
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
        let sql = "SELECT 1 FROM publication WHERE repo=? AND json_extract(report,'$.tree')=?";
        !named.contains(path)
            && unused::open(path)
                .and_then(|conn| conn.prepare(sql)?.exists([scope, snapshot.tree()]))
                .unwrap_or(false)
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
    /// The path, whether it changed, whether it was too large to index and
    /// whether it is left to the parser because of its configuration or
    /// because no name in it has an answer here.
    paths: Vec<(String, bool, bool, bool)>,
    /// It does not say which configurations it used, and that matters here.
    outdated: bool,
}

// An open file can be read repeatedly as the parser catches up or a
// continuation arrives. Keep just its decoded records, never a whole index.
struct ReaderState {
    conn: Connection,
    descriptions: String,
    ambiguous: HashSet<usize>,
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
    /// Places already looked up. Thousands of lists can share the same ones.
    free: RefCell<HashMap<(usize, Span), bool>>,
    /// An inner index that also holds the file, for names this one lacks.
    rest: Option<Box<File<'a>>>,
}
struct Contents {
    sites: Vec<Site>,
    symbols: HashMap<usize, Symbol>,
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

    /// Whether it was made for what this one around it leaves out.
    fn fills(&self, outer: &Self) -> bool {
        self.built.as_ref().is_some_and(|b| b.automatic)
            && self.language == outer.language
            && self.project() != outer.project()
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
        if snapshot.tree().is_empty() || snapshot.omitted_count() != 0 {
            return None;
        }
        let conn = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .ok()?;
        // Attachments are replaced atomically, never edited in place. Keep
        // one read transaction instead of reopening it for each target.
        conn.execute_batch("BEGIN").ok()?;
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
        let package = if conn.table_exists(None, "globals").ok()? {
            "EXISTS(SELECT 1 FROM globals g WHERE g.id=?1 AND g.symbol GLOB 'scip-go */')"
        } else {
            "0"
        };
        let descriptions = format!(
            "SELECT signature,help,origin,owner,name,{source},{elsewhere},{package}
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
                last: None,
            }),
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
            + self.symbols.capacity() * size_of::<(usize, Symbol)>()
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
        let mut descriptions = conn.prepare_cached(&self.descriptions)?;
        let mut definitions = conn.prepare_cached(
            "SELECT line,col,last,file FROM sites WHERE sym=?1 AND def=1
             ORDER BY file,line,col LIMIT 65",
        )?;
        let mut declaration =
            conn.prepare_cached("SELECT preview FROM excerpts WHERE file=?1 AND line=?2")?;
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
                let mut definitions: Vec<_> = definitions
                    .query_map([site.sym], |row| {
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
                        d.declaration = Some(
                            declaration
                                .query_row(params![d.file, d.span.line], |row| {
                                    row.get::<_, String>(0)
                                })?
                                .into_boxed_str(),
                        );
                    }
                }
                e.insert(descriptions.query_row([site.sym], |row| {
                    // Only a missing declaration can use a parser target.
                    // NULL marks a dependency, even when the name matches.
                    let fallback = if definitions.is_empty()
                        && let Some(path) = row.get(5)?
                    {
                        Some(Box::new(Fallback {
                            name: row.get(4)?,
                            path,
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
                        elsewhere: row.get(6)?,
                        package: row.get(7)?,
                        definitions,
                    })
                })?);
            }
            sites.push(site);
        }
        Ok(Contents { sites, symbols })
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
    closest(path, || {
        let holders = indexes.iter().copied().filter(|db| db.covers(path));
        holders.filter(|db| {
            let mut outer = indexes.iter().filter(|outer| db.fills(outer));
            !outer.any(|outer| outer.covers(path))
        })
    })
}

fn closest<'a, I: Iterator<Item = &'a Database>>(
    path: &str,
    owners: impl Fn() -> I,
) -> Option<&'a Database> {
    let depth = |db: &Database| match db.project() {
        "." => 1,
        p if inside(path, p) => 1 + p.len(),
        _ => 0,
    };
    let closest = owners().map(depth).max()?;
    let mut owners = owners().filter(|db| depth(db) == closest);
    let first = owners.next()?;
    owners.next().is_none().then_some(first)
}

// The partial index for missing definitions covers line=0. Binding a
// bare parameter makes SQLite replan on every run to check whether it
// could use that index. The cast keeps the positive line lookup stable.
const CHECK_TARGET: &str = "SELECT 1 WHERE NOT EXISTS (SELECT 1 FROM sites
    WHERE file=?1 AND line=CAST(?2 AS INTEGER) AND last>=?3 AND col<=?4 AND def=1)";
const SAME_NAME_AT: &str = "SELECT 1 FROM sites
    WHERE file=?1 AND line=CAST(?2 AS INTEGER) AND col=?3 AND last=?4 AND sym=?5";

impl ReaderState {
    /// The version that this index gave to code of its project, where it says
    /// when that was built and not what the code is. scip-go takes the commit or
    /// a tag, scip-python the commit if pyproject.toml has no version.
    fn version(&self, db: &Database) -> Option<String> {
        // What a build here defines is always code of its own project. One
        // attached by hand can define code of others.
        db.built.as_ref()?;
        let sql = "SELECT symbol FROM globals JOIN sites ON sym=id WHERE def=1 LIMIT 1";
        let symbol: String = self.conn.query_row(sql, [], |r| r.get(0)).ok()?;
        let version = display::identity(&symbol)?.1;
        let commit = version.len() >= 40 && version.bytes().all(|b| b.is_ascii_hexdigit());
        (db.language == "go" || db.language == "python" && commit).then(|| version.to_owned())
    }
}

impl<'db> File<'db> {
    pub(crate) fn at(indexes: &'db [&'db Database], path: &str, line: Option<u32>) -> Option<Self> {
        let open = |db: &'db Database| {
            let mut file = db.file(path, line).ok()?;
            file.indexes = indexes;
            Some(file)
        };
        let owner = owner(indexes, path)?;
        let mut file = open(owner)?;
        // Other features can bring code in the same file.
        let holders = || indexes.iter().copied().filter(|db| db.covers(path));
        let inner = closest(path, holders).filter(|db| db.fills(owner));
        file.rest = inner.and_then(open).map(Box::new);
        Some(file)
    }

    /// The index with the answer for this name: the inner one where the owner
    /// has none, or knows only that it comes from elsewhere.
    fn answering(&self, line: u32, column: u32) -> &Self {
        let answer = |file: &Self| {
            let answer = file.definition(file.site(line, column)?)?;
            Some(!matches!(answer, Answer::External { .. }))
        };
        let rest = self.rest.as_deref();
        rest.filter(|r| answer(r) > answer(self)).unwrap_or(self)
    }

    fn definition<'a>(&'a self, site: &'a Site) -> Option<Answer<'a>> {
        let info = &self.data.symbols[&site.sym];
        let help = site.note.as_deref().unwrap_or(&info.help);
        let documentation = (!help.is_empty()).then_some(help);
        let signature = (!info.signature.is_empty()).then_some(info.signature.as_str());
        match info.definitions.as_slice() {
            [] => (!info.origin.is_empty() || documentation.is_some() || signature.is_some())
                .then_some(Answer::External {
                    origin: &info.origin,
                    signature,
                    documentation,
                }),
            [place] if !info.elsewhere || site.definition => Some(Answer::Jump {
                badge: Badge::Scip,
                target: Location {
                    signature: place.declaration.as_deref().or(signature),
                    documentation,
                    container: info.owner.as_deref(),
                    ..self.db.location((place.file, place.span))
                },
            }),
            choices => Some(Answer::Matches {
                badge: Badge::Scip,
                targets: choices
                    .iter()
                    .take(LIMIT)
                    .map(|p| Location {
                        signature: p.declaration.as_deref().or(signature),
                        ..self.db.location((p.file, p.span))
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
            std::ptr::eq(self.answering(line, column), *file)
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
        let site = self.site(span.line, span.columns[0])?;
        let symbol = &self.data.symbols[&site.sym];
        (symbol.package && !site.definition).then_some(&symbol.help)
    }

    /// The files that use a member of this name to which the index gave no
    /// symbol, if this is such a member. Each has its exact uses, which
    /// are not to be listed again.
    pub(crate) fn unnamed(&self, line: u32, column: u32) -> HashMap<&str, HashSet<Span>> {
        let mut found = HashMap::new();
        let Some(site) = self.site(line, column) else {
            return found;
        };
        // "(property) demo: boolean" or "(method) load(): void".
        let signature = &self.data.symbols[&site.sym].signature;
        let (kind, _) = signature.split_once(") ").unwrap_or_default();
        if !kind.starts_with('(') || matches!(kind, "(parameter" | "(type parameter") {
            return found;
        }
        let name = "SELECT name FROM symbols WHERE id=?1 AND NOT EXISTS (
            SELECT 1 FROM globals WHERE id=?1)";
        let name = |conn: &Connection| conn.query_row(name, [site.sym], |r| r.get::<_, String>(0));
        let Ok(name) = name(&self.db.reader.lock().unwrap().conn) else {
            return found;
        };
        for db in self.indexes {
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
        let conn = &self.db.reader.lock().unwrap().conn;
        if let Ok(mut uses) = conn.prepare("SELECT line,col,last,file FROM sites WHERE sym=?") {
            let uses = uses.query_map([site.sym], |r| Ok((span(r)?, r.get::<_, usize>(3)?)));
            for (span, file) in uses.into_iter().flatten().flatten() {
                if let Some(exact) = found.get_mut(self.db.paths[file].0.as_str()) {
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
        let this = self.answering(span.line, span.columns[0]);
        if !std::ptr::eq(this, self) {
            return this.can_define(span, index, target);
        }
        let Some(site) = self.site(span.line, span.columns[0]) else {
            return false;
        };
        // Reject namesakes from the symbol we already loaded. A single
        // dependency use can have dozens of parser candidates.
        let symbol = &self.data.symbols[&site.sym];
        let Some(fallback) = &symbol.fallback else {
            return false;
        };
        // The import resolved a file with a slash in front from its package.
        // TypeScript names others from the project it was run in.
        let (file, from) = match fallback.path.strip_prefix('/') {
            Some(file) => (file, "."),
            None => (fallback.path.as_str(), self.db.project()),
        };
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
        let Some(file) = self.db.id(target.path) else {
            return true;
        };
        let (line, [start, end]) = (target.span.line, target.span.columns);
        let mut free = self.free.borrow_mut();
        *free
            .entry((file, target.span))
            .or_insert_with(|| self.exists(CHECK_TARGET, params![file, line, start, end]))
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
        let this = self.answering(span.line, span.columns[0]);
        if !std::ptr::eq(this, self) {
            return this.favors(span, index, target);
        }
        let Some(site) = self.site(span.line, span.columns[0]) else {
            return false;
        };
        let fallback = &self.data.symbols[&site.sym].fallback;
        if fallback.as_ref().is_some_and(|f| !f.path.is_empty()) {
            return self.can_define(span, index, target);
        }
        if target.kind != Some(Kind::Module) {
            return false;
        }
        // rust-analyzer links the name in "mod escape;" to the module.
        let (line, [start, end]) = (target.span.line, target.span.columns);
        self.db.id(target.path).is_some_and(|file| {
            self.exists(SAME_NAME_AT, params![file, line, start, end, site.sym])
        })
    }

    /// What the inner index calls the name at this place, if it leads to the
    /// same definition. A project of its own can have another package name.
    fn inner(&self, db: &Database, site: &Site) -> Option<usize> {
        let rest = self.rest.as_deref().filter(|r| std::ptr::eq(r.db, db))?;
        let same = rest.site(site.span.line, site.span.columns[0])?;
        let target = |file: &Self, site: &Site| match file.definition(site)? {
            Answer::Jump { target, .. } => Some((target.path.to_owned(), target.span)),
            _ => None,
        };
        (target(self, site)? == target(rest, same)?).then_some(same.sym)
    }

    // Numeric IDs are private to one export. Only a full global SCIP symbol
    // can link uses in another. Old exports and local symbols stand alone.
    fn uses(&self, site: &Site, offset: usize) -> Option<(Vec<Location<'_>>, usize, bool)> {
        let key: Option<String> = self
            .db
            .reader
            .lock()
            .ok()?
            .conn
            .query_row("SELECT symbol FROM globals WHERE id=?", [site.sym], |r| {
                r.get(0)
            })
            .ok()
            .filter(|key: &String| display::name(key).is_some_and(|n| n.qualified));
        let version = self.db.reader.lock().ok()?.version(self.db);
        let mut targets = vec![];
        let mut count = 0;
        let mut incomplete = false;
        // An index around another one can hold the same places.
        let filled = |db: &Database| self.indexes.iter().any(|outer| db.fills(outer));
        let nested = self.indexes.iter().any(|db| filled(db));
        let mut listed = HashSet::new();
        for db in std::iter::once(self.db).chain(
            self.indexes
                .iter()
                .copied()
                .filter(|db| !std::ptr::eq(*db, self.db)),
        ) {
            let reader = db.reader.lock().ok()?;
            let id = if std::ptr::eq(db, self.db) {
                site.sym
            } else if let Some(sym) = self.inner(db, site) {
                sym
            } else {
                let find = |key: &str| {
                    reader
                        .conn
                        .query_row("SELECT id FROM globals WHERE symbol=?", [key], |r| r.get(0))
                        .ok()
                };
                let Some(id) = key.as_ref().and_then(|key| {
                    find(key).or_else(|| {
                        // scip-go gives "." to the other modules of a go.work.
                        // Another workspace can have another module of that path.
                        let work = db.workspace().filter(|w| self.db.workspace() == Some(w));
                        let known =
                            |own: Option<String>| own.into_iter().chain(work.map(|_| ".".into()));
                        let (_, asked) = display::identity(key)?;
                        known(version.clone()).find(|v| v == asked)?;
                        known(reader.version(db))
                            .find_map(|v| find(&display::with_version(key, &v)?))
                    })
                }) else {
                    continue;
                };
                id
            };
            let missing = "SELECT 1 FROM sites WHERE sym=? AND line=0";
            let mut check = reader.conn.prepare_cached(missing).ok()?;
            incomplete |= check.exists([id]).ok()?;
            let mut query=reader.conn.prepare_cached(
                "SELECT line,col,last,file,def,preview FROM sites JOIN excerpts USING(file,line)
                WHERE sym=?1 ORDER BY def DESC,file,line,col").ok()?;
            let mut rows = query.query([id]).ok()?;
            while targets.len() <= LIMIT
                && let Some(row) = rows.next().ok()?
            {
                let file: usize = row.get(3).ok()?;
                let path = &db.paths[file].0;
                if !self.indexes.is_empty()
                    && !owner(self.indexes, path)
                        .is_some_and(|o| std::ptr::eq(o, db) || db.fills(o))
                {
                    continue;
                }
                let place = span(row).ok()?;
                if nested && !listed.insert((path, place.line, place.columns[0])) {
                    continue;
                }
                count += 1;
                if count > offset {
                    targets.push(Location {
                        kind: row.get::<_, bool>(4).ok()?.then_some(Kind::Declaration),
                        excerpt: Some(row.get::<_, String>(5).ok()?.into_boxed_str()),
                        ..db.location((file, place))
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
        let this = self.answering(line, column);
        if !std::ptr::eq(this, self) {
            return this.page(line, column, uses, offset);
        }
        let site = self.site(line, column)?;
        if !uses {
            return Some((site.span, self.definition(site)?, 0, false));
        }
        // An unverified local id without a definition or documentation
        // does not own the name in the hover stream or the uses list.
        self.definition(site)?;
        let (mut targets, exact, incomplete) = self.uses(site, offset)?;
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
