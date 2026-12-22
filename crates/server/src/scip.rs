//! Optional, immutable navigation data. Only explicit agent/CLI calls import a
//! file. The reader opens the resulting lookup tables for the exact saved tree.
mod display;
mod import;
mod inputs;
pub(crate) use inputs::{Built, Inputs, repositories};
#[cfg(test)]
mod tests;
mod wire;
use anyhow::{Result, ensure};
use rusqlite::{Connection, OpenFlags, params};
use rvw_git::{Reader, Snapshot};
use rvw_intelligence::navigation::{Answer, Badge, Index, Kind, Link, Location, Span};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const LIMIT: usize = 64;

// A clean WORKTREE and the commit it was captured from share an index.
// Any change to the saved tree (including imports outside the file) breaks
// the match. The same commit in a separate repository stays independent.
pub(crate) fn path(root: &Path, scope: &str, snapshot: &Snapshot) -> PathBuf {
    let mut key = blake3::Hasher::new();
    key.update(scope.as_bytes())
        .update(&[0])
        .update(
            snapshot
                .commit()
                .or(snapshot.checkout())
                .unwrap_or("")
                .as_bytes(),
        )
        .update(&[0])
        .update(snapshot.tree().as_bytes());
    root.join("scip")
        .join(format!("v1-{}.sqlite", key.finalize().to_hex()))
}

fn producer(tool: &str) -> &'static str {
    crate::indexing::RECIPES
        .iter()
        .find(|r| r.indexer == tool)
        .map_or("prebuilt", |r| r.language)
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

#[derive(Clone, Copy)]
struct Limit {
    key: &'static str,
    value: usize,
    ceiling: usize,
}

impl Limit {
    fn check(self, count: u64) -> Result<()> {
        if count > self.value as u64 {
            let Self {
                key,
                value,
                ceiling,
            } = self;
            let advice = if count <= ceiling as u64 {
                format!("Raise {key} up to {ceiling} or index a narrower scope.")
            } else {
                format!("The maximum is {ceiling}. Index a narrower scope.")
            };
            anyhow::bail!("SCIP reached {count}, exceeding {key}={value}. {advice}");
        }
        Ok(())
    }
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
    language: Option<&str>,
    settings: &crate::settings::Snapshot,
) -> Result<Value> {
    ensure!(
        !snapshot.tree().is_empty() && snapshot.omitted_count() == 0,
        "SCIP needs a complete saved Git tree"
    );
    let existing = Database::all(root, scope, snapshot, None);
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
            });
            let stats = import::compile(input, reader, snapshot, conn, limits)?;
            let language = inputs
                .map(|i| i.built.language.as_str())
                .or(language)
                .unwrap_or_else(|| producer(&stats.tool));
            result["language"] = json!(language);
            // Keep replacing an older, unsuffixed publication in its original slot.
            let target = existing
                .iter()
                .find(|db| db.language == language)
                .map(|db| db.path.clone())
                .unwrap_or_else(|| {
                    if target.exists() {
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
            // Save the report with the index. Publishing both takes one rename.
            conn.execute(
                "CREATE TABLE publication AS SELECT ? AS repo, ? AS report",
                params![scope, result.to_string()],
            )?;
            if let Some(inputs) = inputs {
                let now = reader.snapshot("WORKTREE")?;
                ensure!(
                    now.tree() == snapshot.tree() && now.checkout() == snapshot.checkout(),
                    "Files changed while the index was building. Build again."
                );
                inputs.verify(Path::new(scope), snapshot, &stats.paths, conn)?;
            }
            Ok(target)
        })?;
        tmp.as_file().sync_all()?;
        if let Some(inputs) = inputs {
            inputs.transfer.attach(tmp, &target)?;
        } else {
            tmp.persist(target)?;
        }
    } else {
        let mut removed = false;
        for db in existing {
            if language.is_none_or(|l| l == db.language) {
                fs::remove_file(db.path)?;
                removed = true;
            }
        }
        result["removed"] = json!(removed);
    }
    Ok(result)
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
    paths: Vec<(String, bool, bool)>,
}

// An open file can be read repeatedly as the parser catches up or a
// continuation arrives. Keep just its decoded records, never a whole index.
struct ReaderState {
    conn: Connection,
    check_target: String,
    last: Option<(String, Arc<Contents>)>,
}

struct Site {
    span: Span,
    sym: usize,
    note: Option<String>,
}
struct Symbol {
    signature: String,
    help: String,
    origin: String,
    owner: Option<String>,
    shared: bool,
    definitions: Vec<Definition>,
}
struct Definition {
    source: Option<usize>,
    file: usize,
    span: Span,
    declaration: Option<Box<str>>,
}

pub(crate) struct File<'a> {
    db: &'a Database,
    indexes: &'a [&'a Database],
    data: Arc<Contents>,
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
        let base = path(root, scope, snapshot);
        std::iter::once(base.clone())
            .chain(
                crate::indexing::RECIPES
                    .iter()
                    .map(|r| r.language)
                    .chain(["prebuilt"])
                    .map(|l| base.with_extension(format!("{l}.sqlite"))),
            )
            .filter_map(|p| Self::read(p, snapshot, other))
            .collect()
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
                Ok((name, changed, row.get("skipped").unwrap_or(false)))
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
        // NULL marks a dependency. A file descriptor can be followed by
        // namespace descriptors. Compare whole path components.
        let check_target = format!(
            "SELECT 1 FROM symbols WHERE id=?1 AND (name='' OR name=?2)
             AND (owner IS NULL OR owner=?3)
             AND ({source}='' OR instr({source},?4 || '/')=1)
             AND NOT EXISTS (SELECT 1 FROM sites
                WHERE file=(SELECT id FROM files WHERE path=?4)
                AND line=?5 AND last>=?6 AND col<=?7 AND def=1)"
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
                check_target,
                last: None,
            }),
            paths,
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
        self.paths
            .binary_search_by(|(p, ..)| p.as_str().cmp(path))
            .is_ok_and(|i| !self.paths[i].2)
    }

    fn load(&self, path: &str, line: Option<u32>, dbs: &[&Self]) -> rusqlite::Result<File<'_>> {
        // Source slots refer to this exact ordered set of current indexes.
        let ids = identity(dbs).unwrap_or_default();
        let cache = format!("{path}\0{ids}");
        let reader = self.reader.lock().unwrap();
        if let Some((cached, data)) = &reader.last
            && cached == &cache
        {
            return Ok(File {
                db: self,
                indexes: &[],
                data: data.clone(),
            });
        }
        let mut keys = Vec::new();
        let mut data = reader.load(path, line, dbs.len() > 1, &mut keys)?;
        drop(reader); // Never lock two index readers together.
        if !keys.is_empty() {
            for (slot, &db) in dbs.iter().enumerate() {
                if !std::ptr::eq(db, self) {
                    self.extend(&mut data, &keys, dbs, slot)?;
                }
            }
        }
        let data = Arc::new(data);
        if line.is_none() && data.bytes() <= 8 << 20 {
            self.reader.lock().unwrap().last = Some((cache, data.clone()));
        }
        Ok(File {
            db: self,
            data,
            indexes: &[],
        })
    }

    fn extend(
        &self,
        data: &mut Contents,
        keys: &[(usize, String)],
        dbs: &[&Self],
        slot: usize,
    ) -> rusqlite::Result<()> {
        let db = dbs[slot];
        let reader = db.reader.lock().unwrap();
        if !reader.conn.table_exists(None, "globals")? {
            return Ok(()); // Older exports have only private IDs.
        }
        let mut query = reader.conn.prepare_cached(
            "SELECT max(line,1),col,last,file,coalesce(preview,'Defined in this file · too large to index')
             FROM sites LEFT JOIN excerpts USING(file,line)
             WHERE sym=(SELECT id FROM globals WHERE symbol=?) AND def=1 ORDER BY file,line,col LIMIT 65")?;
        for (id, key) in keys {
            let info = data.symbols.get_mut(id).unwrap();
            let mut rows = query.query([key])?;
            let defs = &mut info.definitions;
            while defs.len() <= LIMIT
                && let Some(row) = rows.next()?
            {
                info.shared = true;
                let (file, span) = (row.get::<_, usize>(3)?, span(row)?);
                if !defs.iter().any(|d| {
                    let source = d.source.map_or(self, |i| dbs[i]);
                    d.span == span && source.paths[d.file].0 == db.paths[file].0
                }) {
                    defs.push(Definition {
                        source: Some(slot),
                        file,
                        span,
                        declaration: row.get(4)?,
                    });
                }
            }
        }
        Ok(())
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
    fn load(
        &self,
        path: &str,
        line: Option<u32>,
        join: bool,
        keys: &mut Vec<(usize, String)>,
    ) -> rusqlite::Result<Contents> {
        let conn = &self.conn;
        let mut sites = Vec::new();
        let mut symbols = HashMap::new();
        let mut query = conn.prepare_cached(
            "SELECT line,col,last,sym,note FROM sites
             WHERE file=(SELECT id FROM files WHERE path=?1) AND line BETWEEN ?2 AND ?3
             ORDER BY line,col,last,sym",
        )?;
        let mut descriptions =
            conn.prepare_cached(if join && conn.table_exists(None, "globals")? {
                "SELECT signature,help,origin,owner,symbol FROM symbols LEFT JOIN globals USING(id) WHERE id=?1"
            } else {
                "SELECT signature,help,origin,owner,NULL FROM symbols WHERE id=?1"
            })?;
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
            };
            let (line, [start, end]) = (site.span.line, site.span.columns);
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
            if let std::collections::hash_map::Entry::Vacant(e) = symbols.entry(site.sym) {
                let (signature, help, origin, owner) =
                    descriptions.query_row([site.sym], |row| {
                        if let Some(key) = row.get::<_, Option<String>>(4)?
                            && display::name(&key).is_some_and(|name| name.qualified)
                        {
                            keys.push((site.sym, key));
                        }
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                    })?;
                let mut definitions: Vec<_> = definitions
                    .query_map([site.sym], |row| {
                        Ok(Definition {
                            source: None,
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
                e.insert(Symbol {
                    shared: false,
                    signature,
                    help,
                    origin,
                    owner,
                    definitions,
                });
            }
            sites.push(site);
        }
        Ok(Contents { sites, symbols })
    }
}

impl Database {
    fn location(&self, (id, span): (usize, Span)) -> Location<'_> {
        let (path, changed, _) = &self.paths[id];
        Location {
            path,
            span,
            kind: None,
            signature: None,
            excerpt: None,
            documentation: None,
            documentation_lines: None,
            container: None,
            changed: *changed,
        }
    }
}

pub(crate) fn identity(dbs: &[&Database]) -> Option<String> {
    (!dbs.is_empty()).then(|| {
        dbs.iter()
            .map(|db| db.id.as_str())
            .collect::<Vec<_>>()
            .join(":")
    })
}

pub(crate) fn owner<'a>(indexes: &[&'a Database], path: &str) -> Option<&'a Database> {
    let mut owners = indexes.iter().copied().filter(|db| db.covers(path));
    let first = owners.next()?;
    owners.next().is_none().then_some(first)
}

impl<'db> File<'db> {
    pub(crate) fn at(indexes: &'db [&'db Database], path: &str, line: Option<u32>) -> Option<Self> {
        let mut file = owner(indexes, path)?.load(path, line, indexes).ok()?;
        file.indexes = indexes;
        Some(file)
    }
    fn definition<'a>(&'a self, site: &'a Site) -> Option<Answer<'a>> {
        let info = &self.data.symbols[&site.sym];
        let help = site.note.as_deref().unwrap_or(&info.help);
        let documentation = (!help.is_empty()).then_some(help);
        let signature = (!info.signature.is_empty()).then_some(info.signature.as_str());
        let source = |d: &Definition| d.source.map_or(self.db, |i| self.indexes[i]);
        match info.definitions.as_slice() {
            [] => (!info.origin.is_empty() || documentation.is_some() || signature.is_some())
                .then_some(Answer::External {
                    origin: &info.origin,
                    signature,
                    documentation,
                }),
            [place] => Some(Answer::Jump {
                badge: Badge::Scip,
                target: Location {
                    signature: place.declaration.as_deref().or(signature),
                    documentation,
                    container: info.owner.as_deref(),
                    ..source(place).location((place.file, place.span))
                },
            }),
            choices => Some(Answer::Matches {
                badge: Badge::Scip,
                targets: choices
                    .iter()
                    .take(LIMIT)
                    .map(|p| Location {
                        signature: p.declaration.as_deref().or(signature),
                        ..source(p).location((p.file, p.span))
                    })
                    .collect(),
                truncated: choices.len() > LIMIT,
            }),
        }
    }

    // A SCIP path is relative to a package, which can occur twice in a
    // snapshot. Keep the parser's choices even when the owner called the
    // symbol external. Never jump on a foreign row alone.
    pub(crate) fn reconcile<'a>(
        &self,
        path: &str,
        span: Span,
        answer: &mut Answer<'a>,
        index: &'a Index,
        pending: bool,
    ) -> bool {
        let column = span.columns[0];
        let site = self
            .site(span.line, column)
            .expect("SCIP answer has a source");
        let info = &self.data.symbols[&site.sym];
        if !info.shared {
            return false;
        }
        let (mut targets, mut truncated) = match std::mem::replace(answer, Answer::None) {
            Answer::Jump { target, .. } => (vec![target], false),
            Answer::Matches {
                targets, truncated, ..
            } => (targets, truncated),
            _ => unreachable!(),
        };
        let mut confirmed = info.definitions[0].source.is_none();
        if index.name_span(path, span.line, column) == Some(span) {
            let extra = match index.lookup(path, span.line, column) {
                Answer::Jump { target, .. } => vec![target],
                Answer::Matches {
                    targets,
                    truncated: more,
                    ..
                } => {
                    truncated |= more;
                    targets
                }
                _ => vec![],
            };
            for t in extra {
                if targets.iter().any(|d| d.path == t.path && d.span == t.span) {
                    // A skipped source can make an unrelated guess look unique.
                    confirmed |= !index.incomplete;
                } else {
                    targets.push(t);
                }
            }
        }
        *answer = if confirmed && !pending && !truncated && targets.len() == 1 {
            Answer::Jump {
                badge: Badge::Scip,
                target: targets.pop().unwrap(),
            }
        } else {
            Answer::Matches {
                badge: if pending {
                    Badge::BestMatches
                } else {
                    Badge::Scip
                },
                targets,
                truncated,
            }
        };
        true
    }

    pub(crate) fn links(&self) -> impl Iterator<Item = Link<'_>> {
        self.data.sites.iter().filter_map(|site| {
            Some(Link {
                span: site.span,
                answer: self.definition(site)?,
                doc: None,
            })
        })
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
        let Some(site) = self.site(span.line, span.columns[0]) else {
            return false;
        };
        let name = index.target_name(target).map(import::spelling);
        let reader = self.db.reader.lock().unwrap();
        reader
            .conn
            .prepare_cached(&reader.check_target)
            .and_then(|mut query| {
                query.exists(params![
                    site.sym,
                    name,
                    target.container,
                    target.path,
                    target.span.line,
                    target.span.columns[0],
                    target.span.columns[1]
                ])
            })
            .unwrap_or(false)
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
        let mut targets = vec![];
        let mut count = 0;
        let mut incomplete = false;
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
                let Some(id) = key.as_ref().and_then(|k| {
                    reader
                        .conn
                        .query_row("SELECT id FROM globals WHERE symbol=?", [k], |r| r.get(0))
                        .ok()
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
                if self.indexes.len() > 1 && owner(self.indexes, &db.paths[file].0).is_none() {
                    continue;
                }
                count += 1;
                if count > offset {
                    targets.push(Location {
                        kind: row.get::<_, bool>(4).ok()?.then_some(Kind::Declaration),
                        excerpt: Some(row.get::<_, String>(5).ok()?.into_boxed_str()),
                        ..db.location((file, span(row).ok()?))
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
