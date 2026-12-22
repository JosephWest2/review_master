//! Optional, immutable navigation data. Only explicit agent/CLI calls import a
//! file. The reader opens the resulting lookup tables for the exact saved tree.
mod display;
mod import;
mod inputs;
pub(crate) use inputs::{Inputs, summaries};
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

fn selection(root: &Path, scope: &str) -> PathBuf {
    root.join("scip")
        .join(format!("{}.latest", blake3::hash(scope.as_bytes())))
}

// A cache hit selects an immutable attachment without modifying its database.
pub(crate) fn select(root: &Path, scope: &str, target: &Path) -> Result<()> {
    let latest = selection(root, scope);
    let tmp = tempfile::NamedTempFile::new_in(latest.parent().unwrap())?;
    fs::write(tmp.path(), target.file_name().unwrap().as_encoded_bytes())?;
    tmp.as_file().sync_all()?;
    ensure!(target.is_file(), "Index was removed. Build again.");
    tmp.persist(latest)?;
    Ok(())
}

pub(crate) fn change(
    root: &Path,
    scope: &str,
    reader: &Reader,
    snapshot: &Snapshot,
    file: Option<&Path>,
    inputs: Option<&Inputs>,
) -> Result<Value> {
    ensure!(
        !snapshot.tree().is_empty() && snapshot.omitted_count() == 0,
        "SCIP needs a complete saved Git tree"
    );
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
        let stats = import::compile(input, reader, snapshot, tmp.path())?;
        if let Some(inputs) = inputs {
            let now = reader.snapshot("WORKTREE")?;
            ensure!(
                now.tree() == snapshot.tree() && now.checkout() == snapshot.checkout(),
                "Files changed while the index was building. Build again."
            );
            inputs.verify(Path::new(scope), snapshot, &stats.paths, tmp.path())?;
        }
        tmp.as_file().sync_all()?;
        if let Some(inputs) = inputs {
            inputs.transfer.attach(tmp, &target)?;
            select(root, scope, &target)?;
        } else {
            tmp.persist(target)?;
        }
        result["documents"] = json!(stats.documents);
        result["occurrences"] = json!(stats.occurrences);
        result["tool"] = json!(stats.tool);
        // Each is "path: reason". Ten show the pattern; the count is exact.
        result["skipped"] = json!(stats.skipped.len());
        result["skipped_files"] = json!(stats.skipped.iter().take(10).collect::<Vec<_>>());
    } else {
        result["removed"] = json!(match fs::remove_file(target) {
            Ok(()) => true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => return Err(e.into()),
        });
    }
    Ok(result)
}

pub(crate) struct Database {
    // The identity travels with the immutable file, so an idle cache eviction
    // or a daemon restart cannot invalidate a continuation on its own.
    pub(crate) id: String,
    extra: Option<HashMap<String, String>>,
    pub(crate) built: Option<inputs::Built>,
    reader: Mutex<ReaderState>,
    paths: Vec<(String, bool)>,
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
    definitions: Vec<Definition>,
}
struct Definition {
    file: usize,
    span: Span,
    declaration: Option<Box<str>>,
}

pub(crate) struct File<'a> {
    db: &'a Database,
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
    pub(crate) fn open(
        root: &Path,
        scope: &str,
        snapshot: &Snapshot,
        other: Option<&Snapshot>,
    ) -> Option<Self> {
        if snapshot.tree().is_empty() || snapshot.omitted_count() != 0 {
            return None;
        }
        let conn = Connection::open_with_flags(
            path(root, scope, snapshot),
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
            .prepare("SELECT path FROM files ORDER BY id")
            .ok()?
            .query_map([], |row| {
                let name: String = row.get(0)?;
                let changed =
                    other.is_some_and(|b| b.files().get(&name) != snapshot.files().get(&name));
                Ok((name, changed))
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
        Some(Self {
            built,
            extra,
            id,
            reader: Mutex::new(ReaderState {
                conn,
                check_target,
                last: None,
            }),
            paths,
        })
    }

    // Read the source positions in file order. Fetch documentation and the
    // definition list once per symbol, even for a file with thousands of uses.
    /// Whether the export answers for this file. Uses in other files can
    /// only come from the parser.
    pub(crate) fn covers(&self, path: &str) -> bool {
        self.paths
            .binary_search_by(|(p, _)| p.as_str().cmp(path))
            .is_ok()
    }

    pub(crate) fn file(&self, path: &str, line: Option<u32>) -> rusqlite::Result<File<'_>> {
        let mut reader = self.reader.lock().unwrap();
        if let Some((cached, data)) = &reader.last
            && cached == path
        {
            return Ok(File {
                db: self,
                data: data.clone(),
            });
        }
        let data = Arc::new(reader.load(path, line)?);
        if line.is_none() && data.bytes() <= 8 << 20 {
            reader.last = Some((path.to_owned(), data.clone()));
        }
        Ok(File { db: self, data })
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
    fn load(&self, path: &str, line: Option<u32>) -> rusqlite::Result<Contents> {
        let conn = &self.conn;
        let mut sites = Vec::new();
        let mut symbols = HashMap::new();
        let mut query = conn.prepare_cached(
            "SELECT line,col,last,sym,note FROM sites
             WHERE file=(SELECT id FROM files WHERE path=?1) AND line BETWEEN ?2 AND ?3
             ORDER BY line,col,last,sym",
        )?;
        let mut descriptions =
            conn.prepare_cached("SELECT signature,help,origin,owner FROM symbols WHERE id=?1")?;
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
                let (signature, help, origin, owner) = descriptions
                    .query_row([site.sym], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                    })?;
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
                if definitions.len() > 1 {
                    for d in definitions.iter_mut().take(LIMIT) {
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

impl File<'_> {
    fn location(&self, (id, span): (usize, Span)) -> Location<'_> {
        let (path, changed) = &self.db.paths[id];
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
            [place] => Some(Answer::Jump {
                badge: Badge::Scip,
                target: Location {
                    signature,
                    documentation,
                    container: info.owner.as_deref(),
                    ..self.location((place.file, place.span))
                },
            }),
            choices => Some(Answer::Matches {
                badge: Badge::Scip,
                targets: choices
                    .iter()
                    .take(LIMIT)
                    .map(|p| Location {
                        signature: p.declaration.as_deref(),
                        ..self.location((p.file, p.span))
                    })
                    .collect(),
                truncated: choices.len() > LIMIT,
            }),
        }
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

    /// The length of the use list `lookup` pages through.
    pub(crate) fn use_count(&self, line: u32, column: u32) -> usize {
        let Some(site) = self.site(line, column) else {
            return 0;
        };
        let reader = self.db.reader.lock().unwrap();
        reader
            .conn
            .query_row(
                "SELECT count(*) FROM sites JOIN excerpts USING(file,line) WHERE sym=?1",
                [site.sym],
                |row| row.get(0),
            )
            .unwrap_or(0)
    }

    pub(crate) fn lookup(
        &self,
        line: u32,
        column: u32,
        uses: bool,
        offset: usize,
    ) -> Option<(Span, Answer<'_>)> {
        let site = self.site(line, column)?;
        if !uses {
            return Some((site.span, self.definition(site)?));
        }
        // An unverified local id without a definition or documentation
        // does not own the name in the hover stream or the uses list.
        self.definition(site)?;
        let reader = self.db.reader.lock().unwrap();
        let mut query = reader
            .conn
            .prepare_cached(
                "SELECT line,col,last,file,def,preview FROM sites JOIN excerpts USING(file,line)
             WHERE sym=?1 ORDER BY def DESC,file,line,col LIMIT 65 OFFSET ?2",
            )
            .ok()?;
        let mut targets = query
            .query_map(params![site.sym, offset], |row| {
                Ok(Location {
                    kind: row.get::<_, bool>(4)?.then_some(Kind::Declaration),
                    excerpt: Some(row.get::<_, String>(5)?.into_boxed_str()),
                    ..self.location((row.get(3)?, span(row)?))
                })
            })
            .ok()?
            .collect::<rusqlite::Result<Vec<_>>>()
            .ok()?;
        let truncated = targets.len() > LIMIT;
        targets.truncate(LIMIT);
        Some((
            site.span,
            Answer::Matches {
                badge: Badge::ScipUses,
                targets,
                truncated,
            },
        ))
    }
}
