//! Translate SCIP to private lookup tables once, against saved Git blobs.
//! An export may come from a different checkout and often omits source text.
use super::{Limit, display, dotnet, packages::Directories, wire};
use crate::indexing::parent;
use anyhow::{Context, Result, ensure};
use prost::{Message, bytes::Bytes};
use rusqlite::{Connection, params};
use rvw_git::{Entry, Reader, Snapshot};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs::File,
    io::Read,
    iter::Peekable,
    os::unix::fs::OpenOptionsExt,
    path::Path,
    sync::Arc,
};

// Bound retained strings independently of the record count. Charge each
// allocation even when a later declaration replaces the same evidence.
#[derive(Default)]
struct Strings(usize);
impl Strings {
    fn charge(&mut self, bytes: usize) -> Result<()> {
        self.0 += bytes;
        ensure!(
            self.0 <= 384 << 20,
            "SCIP symbol strings reached {} bytes (maximum 384 MiB). Index a narrower scope.",
            self.0
        );
        Ok(())
    }
}

// The document does not fit the saved file: another tree, or an exporter
// mistake on one line. The parser answers for that file.
#[derive(Debug)]
struct Mismatch(&'static str);
impl std::fmt::Display for Mismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Mismatch {}

// SCIP counts code units. The reader counts scalars and uses one-based
// inclusive spans. Build a map only for the lines that need one.
struct Source<'a> {
    lines: Vec<&'a str>,
    encoding: i32,
    /// A tab counts up to the next stop, as in javac.
    tabs: bool,
    units: HashMap<usize, Vec<(usize, usize)>>,
}
impl<'a> Source<'a> {
    fn new(text: &'a str, encoding: i32, tabs: bool) -> Result<Self> {
        ensure!(
            (0..=3).contains(&encoding),
            "Unknown SCIP position encoding"
        );
        Ok(Self {
            lines: text
                .split('\n')
                .map(|s| s.strip_suffix('\r').unwrap_or(s))
                .collect(),
            encoding,
            tabs,
            units: HashMap::new(),
        })
    }
    // None: the export states no encoding and the position follows a
    // non-ASCII character, so its column cannot be read without guessing.
    fn column(&mut self, row: usize, at: usize) -> Result<Option<(usize, usize)>> {
        let s = self
            .lines
            .get(row)
            .ok_or(Mismatch("SCIP line outside the file"))?;
        let units = self.units.entry(row).or_insert_with(|| {
            let tabs = self.tabs && s.contains('\t');
            if s.is_ascii() && !tabs {
                return vec![];
            }
            // javac's columns have a tab stop every eight. scip-java takes
            // that back only for the tabs a line starts with.
            let leading = s.bytes().take_while(|&b| tabs && b == b'\t').count();
            let mut offset = 0;
            let mut units = vec![(0, 0)];
            for (i, c) in s.char_indices() {
                offset += match self.encoding {
                    _ if tabs && c == '\t' => 8 - offset % 8,
                    2 => c.len_utf16(),
                    3 => 1,
                    _ => c.len_utf8(),
                };
                units.push((offset.saturating_sub(leading * 7), i + c.len_utf8()));
            }
            units
        });
        if units.is_empty() {
            if at > s.len() {
                Err(Mismatch("SCIP column outside the line"))?;
            }
            return Ok(Some((at, at)));
        }
        let found = units.binary_search_by_key(&at, |v| v.0).ok();
        if self.encoding == 0 {
            // UTF-8, UTF-16 and UTF-32 agree only up to the first non-ASCII
            // character. scip-python, for one, states no encoding.
            return Ok(found
                .filter(|&col| col == at)
                .map(|col| (col, units[col].1)));
        }
        let col = found.ok_or(Mismatch("SCIP column outside a character boundary"))?;
        Ok(Some((col, units[col].1)))
    }
}

fn clipped(text: &str, limit: usize) -> &str {
    &text[..text.floor_char_boundary(limit.min(text.len()))]
}

fn docs(parts: &[String]) -> String {
    let mut text = String::new();
    for part in parts {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        if text.len() >= 4096 {
            break;
        }
        text.push_str(clipped(part, 4096 - text.len()));
    }
    text
}

#[derive(Default)]
struct Symbol {
    name: String,
    signature: String,
    help: String,
    display: display::Name,
    declaration: String,
    conflicting: bool,
    /// Only `@overload` forms of a Python function were read so far. The function
    /// itself comes after them.
    overloads: bool,
    external: bool,
    /// scip-dotnet does not find a call of this C# method among its overloads, and
    /// names the first one.
    loose: bool,
    /// How many type parameters a C# type has, and whether something else can have
    /// the same symbol: it is not declared as one part of a whole.
    arity: Option<usize>,
    alone: bool,
    /// Declared as such a part. The second half of a method is not found either.
    part: bool,
    /// Defined by a library too, if it is defined here.
    elsewhere: bool,
    /// A definition here is no specialization, which has "<" after the name.
    primary: bool,
    described: bool,
    /// It has a place whose text was checked.
    used: bool,
    /// The text at a place can be another than the final name.
    differs: bool,
    /// It has a definition on the name of a macro.
    expanded: bool,
    /// The file that is this module.
    file: Option<usize>,
}
impl Symbol {
    /// Library references often have no display name or declaration. A
    /// standard descriptor still provides an independent spelling.
    fn name(&self) -> &str {
        if self.name.is_empty() {
            spelling(&self.display.terminal)
        } else {
            &self.name
        }
    }

    fn rename(&mut self, name: String) {
        self.differs |= self.used && self.name() != name;
        self.name = name;
    }
}

struct Macro {
    word: String,
    /// It stands for its own name, as in "#define errno errno". A local on
    /// it can really be called that.
    own: bool,
}

type Documents = BTreeMap<String, (u64, Bytes)>;

/// The next files that fit one read, each with its size.
fn batch<T>(
    entries: &mut Peekable<impl Iterator<Item = (String, (u64, T))>>,
    reader: &Reader,
) -> Vec<(String, (u64, T))> {
    let mut batch = Vec::new();
    let mut size = 0;
    while let Some((_, (n, _))) = entries.peek() {
        if !batch.is_empty()
            && (batch.len() >= 256 || size + n > reader.budgets().batch_bytes as u64)
        {
            break;
        }
        size += n;
        batch.extend(entries.next());
    }
    batch
}

fn contents<T>(
    batch: &[(String, (u64, T))],
    reader: &Reader,
    snapshot: &Snapshot,
) -> Result<Vec<Option<Arc<[u8]>>>> {
    let names: Vec<_> = batch.iter().map(|(name, _)| name.as_str()).collect();
    reader.contents(snapshot, &names)
}

/// The names of the macros in an index, by "path:line:column" of the #define.
/// An indexer names a definition that a macro produced after the macro's
/// output, and puts it where the macro is used. scip-clang also links that use
/// to the macro, whose symbol is this place. When the snapshot has the same
/// word in both places, the indexer read the line as it is saved.
fn macros(
    docs: &Documents,
    reader: &Reader,
    snapshot: &Snapshot,
) -> Result<HashMap<String, Macro>> {
    let mut places = BTreeMap::<String, (u64, BTreeSet<(usize, usize)>)>::new();
    for (_, record) in docs.values() {
        if !record.windows(2).any(|w| w == b"`!") {
            continue;
        }
        for site in wire::Document::decode(record.clone())?.occurrences {
            let symbol = wire::Occurrence::decode(site)?.symbol;
            if symbol.ends_with("`!")
                && let Some(name) = display::name(&symbol)
                && let Some((rest, column)) = name.terminal.rsplit_once(':')
                && let Some((path, line)) = rest.rsplit_once(':')
                && let (Ok(line @ 1..), Ok(column @ 1..)) = (line.parse(), column.parse())
                && let Some(entry) = snapshot.files().get(path)
            {
                let file = places.entry(path.to_owned()).or_default();
                file.0 = entry.size;
                file.1.insert((line, column));
            }
        }
    }
    let mut words = HashMap::new();
    let mut entries = places.into_iter().peekable();
    while entries.peek().is_some() {
        let batch = batch(&mut entries, reader);
        let blobs = contents(&batch, reader, snapshot)?;
        for ((path, (_, places)), blob) in batch.into_iter().zip(blobs) {
            let text = blob.as_deref().and_then(|b| std::str::from_utf8(b).ok());
            let lines: Vec<_> = text.unwrap_or_default().split('\n').collect();
            for (line, column) in places {
                if let Some((before, name)) = lines
                    .get(line - 1)
                    .and_then(|l| l.split_at_checked(column - 1))
                    && before.split_whitespace().collect::<String>() == "#define"
                {
                    let end = name.find(|c: char| !c.is_alphanumeric() && c != '_');
                    let (word, body) = name.split_at(end.unwrap_or(name.len()));
                    let own = body.trim() == word;
                    let word = word.to_owned();
                    words.insert(format!("{path}:{line}:{column}"), Macro { word, own });
                }
            }
        }
    }
    Ok(words)
}

/// The text of each file of a project whose path is wanted.
fn texts(
    project: &str,
    reader: &Reader,
    snapshot: &Snapshot,
    wanted: impl Fn(&str) -> bool,
    mut each: impl FnMut(&str),
) -> Result<()> {
    let own = |path: &str| project == "." || Path::new(path).starts_with(project);
    let files = snapshot.files().iter();
    let files = files.filter(|(path, _)| own(path) && wanted(path));
    let mut entries = files.map(|(p, e)| (p.clone(), (e.size, ()))).peekable();
    while entries.peek().is_some() {
        let batch = batch(&mut entries, reader);
        for blob in contents(&batch, reader, snapshot)?.into_iter().flatten() {
            each(&String::from_utf8_lossy(&blob));
        }
    }
    Ok(())
}

/// Where a document uses macros that are named by the place of their #define.
fn expansions(occurrences: &[Bytes]) -> Result<HashMap<[usize; 4], Vec<String>>> {
    let mut found = HashMap::<_, Vec<_>>::new();
    for record in occurrences {
        let site = wire::Occurrence::decode(record.clone())?;
        if site.symbol.ends_with("`!")
            && let Some(name) = display::name(&site.symbol)
        {
            found.entry(site.bounds()?).or_default().push(name.terminal);
        }
    }
    Ok(found)
}

/// How scip-go names a module that it knows by its path.
const GO_PATH: &str = "scip-go gomod /";

struct Import<'a> {
    /// The names of saved Go modules by their path.
    modules: HashMap<String, String>,
    limit: &'a Limit,
    macros: HashMap<String, Macro>,
    /// Review Master built the index and compares the sources itself.
    built: bool,
    /// Symbols with a definition that is not where the index says.
    misplaced: Vec<usize>,
    /// Symbols with a definition whose column cannot be read.
    unread: Vec<usize>,
    /// The first definition whose name is not the text there, by file.
    withheld: BTreeMap<usize, usize>,
    /// The first misplaced definition that is worth a report, by file.
    reported: BTreeMap<usize, usize>,
    strings: Strings,
    typescript: bool,
    python: bool,
    clang: bool,
    java: bool,
    dotnet: bool,
    /// Symbols that two projects declare at different places of one file, and the
    /// start of methods whose overloads they count differently.
    unsure: HashSet<String>,
    /// What a type has in some builds only, by both names, and whether the index lacks
    /// some of it. Only if the projects are indexed for several frameworks.
    conditional: Option<HashMap<(String, String), bool>>,
    /// Where two projects that compile a file mean different things in it.
    differing: HashMap<String, HashSet<[usize; 4]>>,
    /// The columns of documents that do not state how they count.
    encoding: i32,
    globals: HashMap<String, usize>,
    locals: HashMap<String, usize>,
    symbols: Vec<Symbol>,
}

pub(super) fn spelling(word: &str) -> &str {
    word.strip_prefix("r#")
        .or_else(|| word.strip_prefix('$'))
        .unwrap_or(word)
        .trim_matches('\x60')
}

impl Import<'_> {
    fn intern(&mut self, mut key: String) -> Result<usize> {
        ensure!(!key.is_empty() && key.len() <= 8192, "Invalid SCIP symbol");
        // Its own index has the other name.
        if key.starts_with(GO_PATH)
            && let Some((package, _)) = display::identity(&key)
            && let Some(path) = package.strip_prefix("gomod ")
            && let Some(name) = self.modules.get(path)
        {
            key = key.replacen(path, name, 1);
        }
        let local = key.starts_with("local ");
        let names = if local {
            &mut self.locals
        } else {
            &mut self.globals
        };
        if let Some(&id) = names.get(&key) {
            return Ok(id);
        }
        let id = self.symbols.len();
        self.limit.count(id as u64 + 1)?;
        let display = if local {
            display::Name::default()
        } else {
            display::name(&key).unwrap_or_default()
        };
        self.strings.charge(
            key.capacity()
                + display.origin.capacity()
                + display.file.capacity()
                + display.terminal.capacity()
                + display.owner.as_ref().map_or(0, String::capacity),
        )?;
        self.symbols.push(Symbol {
            display,
            ..Default::default()
        });
        names.insert(key, id);
        Ok(id)
    }

    fn describe(&mut self, mut info: wire::Symbol, external: bool) -> Result<()> {
        if self.typescript {
            display::typescript_signature(&mut info);
        }
        let overload = self.python && display::python_signature(&mut info);
        let form = self.dotnet.then(|| display::dotnet_signature(&mut info));
        let id = self.intern(info.symbol)?;
        let sym = &mut self.symbols[id];
        sym.external |= external;
        sym.described |= !external;
        sym.loose |= form == Some(true);
        if !info.display_name.is_empty() {
            let mut name = spelling(&info.display_name);
            // scip-java shows an enum constant with its arguments: MAY(5).
            let own = spelling(&sym.display.terminal);
            if !own.is_empty() && name.strip_prefix(own).is_some_and(|s| s.starts_with('(')) {
                name = own;
            }
            sym.conflicting |= !sym.name.is_empty() && sym.name != name;
            self.strings.charge(name.len())?;
            let name = name.to_owned();
            sym.rename(name);
        }
        if let Some(signature) = info.signature {
            let form = clipped(signature.text.trim(), 1024);
            if sym.overloads && overload {
                // One under the other, as far as there is room.
                let more = sym.signature.len() + form.len() < 4096;
                if more && !sym.signature.lines().any(|line| line == form) {
                    self.strings.charge(form.len() + 1)?;
                    sym.signature.push('\n');
                    sym.signature.push_str(form);
                }
            } else if !form.is_empty() && !sym.overloads {
                sym.conflicting |= !sym.signature.is_empty() && sym.signature != form;
                self.strings.charge(form.len())?;
                sym.signature = form.to_owned();
            }
        }
        if !info.documentation.is_empty() {
            let help = docs(&info.documentation);
            // The function itself says more than one of its forms, unless it has
            // nothing but decorators.
            let bare =
                help.starts_with("```python\n@") && help.find("\n```") == Some(help.len() - 4);
            if !(sym.overloads && (overload || bare) && !sym.help.is_empty()) {
                sym.conflicting |= !sym.overloads && !sym.help.is_empty() && sym.help != help;
                self.strings.charge(help.capacity())?;
                sym.help = help;
            }
        }
        sym.overloads = overload;
        Ok(())
    }

    /// Mark the names defined here that a library defines too, and return the
    /// namespaces of the standard library that this source adds to. The index
    /// does not say which definition a use means.
    fn elsewhere(&mut self) -> Vec<usize> {
        let listed = |key: &str| {
            let id = self.globals.get(key);
            id.is_some_and(|&id| self.symbols[id].external)
        };
        let (mut std, mut others) = (Vec::new(), Vec::new());
        for (key, &id) in self.globals.iter().filter(|_| self.clang) {
            let Some((scheme, package)) = display::package(key) else {
                continue;
            };
            let library = key[scheme.len() + package.len()..].starts_with("std/");
            if listed(key) {
                if library && key.ends_with('/') {
                    std.push(id);
                } else {
                    others.push(id);
                }
            } else if !self.symbols[id].primary
                && key.rfind('/').is_some_and(|end| listed(&key[..=end]))
            {
                // scip-clang does not list a template that the library
                // declares before it defines it, such as std::tuple_size. Only
                // the "<" of a specialization shows that there is one.
                others.push(id);
            }
        }
        for id in others {
            self.symbols[id].elsewhere = true;
        }
        std
    }

    /// scip-python calls the module of "from . import types" just "types", as
    /// it does the standard library's, and gives a package installed from its
    /// own source another version. Such a name is left to the parser, and the
    /// list of the module it can mean lacks it. Pairs of both.
    fn uncertain_modules(&self) -> Vec<(usize, usize)> {
        let python = self
            .globals
            .iter()
            .filter(|(key, _)| key.starts_with("scip-python ") && display::module(key));
        let names: HashMap<_, Vec<_>> = python.fold(HashMap::new(), |mut names, (_, &id)| {
            let name = self.symbols[id].display.terminal.as_str();
            names.entry(name).or_insert_with(Vec::new).push(id);
            names
        });
        let mut found = Vec::new();
        for (name, ids) in &names {
            for &id in ids.iter().filter(|&&id| self.symbols[id].file.is_some()) {
                let tails = name.match_indices('.').map(|(dot, _)| &name[dot + 1..]);
                let short = tails.filter_map(|tail| names.get(tail)).flatten();
                let same = ids.iter().filter(|&&other| other != id);
                found.extend(short.chain(same).map(|&other| (other, id)));
            }
        }
        found
    }

    /// The symbols of scip-dotnet that hang on an unreliable number of an overload.
    /// With each, whether it is a method and not a parameter of one, and whether its
    /// definitions do too.
    fn wrong_overloads(&self) -> Vec<(usize, bool, bool)> {
        let mut sets = HashMap::<_, Vec<_>>::new();
        for (key, &id) in &self.globals {
            if let Some((start, number)) = dotnet::overload(key) {
                let all = sets.entry(start).or_default();
                all.push((number, key.ends_with(")."), id));
            }
        }
        let mut wrong = vec![];
        for (start, all) in sets {
            let methods = || all.iter().filter(|(_, method, _)| *method);
            let several = methods().count() > 1;
            let any = |of: fn(&Symbol) -> bool| methods().any(|m| of(&self.symbols[m.2]));
            let halves = several && any(|s| s.part);
            let miscounted = halves || self.unsure.contains(start);
            let loose = several && any(|s| s.loose);
            let wrongs = all.iter().filter(|m| miscounted || loose && m.0.is_empty());
            wrong.extend(wrongs.map(|m| (m.2, m.1, halves)));
        }
        wrong
    }

    /// The properties without a place of their own, each with the parameter of the
    /// record that makes it.
    fn record_properties(&self) -> Vec<(usize, usize)> {
        let own = self
            .globals
            .iter()
            .filter(|(key, _)| key.starts_with(dotnet::OWN));
        own.filter_map(|(key, &property)| {
            let (owner, name) = key.strip_suffix('.')?.rsplit_once('#')?;
            let parameter = |n: &str| self.globals.get(&format!("{owner}#`.ctor`({n}).({name})"));
            let parameter = parameter("").or_else(|| parameter("+1"))?;
            (!self.symbols[property].described && self.symbols[*parameter].described)
                .then_some((property, *parameter))
        })
        .collect()
    }

    fn document(
        &mut self,
        conn: &Connection,
        id: usize,
        doc: wire::Document,
        text: &str,
    ) -> Result<()> {
        self.locals.clear();
        let supplied = !doc.text.is_empty();
        if supplied && doc.text != text {
            Err(Mismatch("SCIP source text differs from the snapshot"))?;
        }
        let encoding = match doc.position_encoding {
            0 => self.encoding,
            stated => stated,
        };
        let mut source = Source::new(text, encoding, self.java)?;
        let starts = (self.dotnet && encoding == 2).then(|| dotnet::starts(text));
        for sym in doc.symbols {
            self.describe(sym, false)?;
        }
        conn.execute(
            "INSERT INTO files(id,path) VALUES(?1,?2)",
            params![id, doc.relative_path],
        )?;
        let mut lines = conn.prepare_cached("INSERT OR IGNORE INTO excerpts VALUES(?1,?2,?3)")?;
        let mut previous = None;
        let mut put = conn.prepare_cached(
            "INSERT INTO sites VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
            ON CONFLICT(file,line,col,last,sym) DO UPDATE SET def=max(def,excluded.def),
            word=iif(excluded.word='','',word)",
        )?;
        let mut missing =
            conn.prepare_cached("INSERT OR IGNORE INTO sites VALUES(?1,0,1,1,?2,0,NULL,NULL)")?;
        // Without a word to check, for a module.
        let mut named =
            conn.prepare_cached("INSERT OR IGNORE INTO sites VALUES(?1,?2,?3,?4,?5,?6,NULL,NULL)")?;
        let mut unnamed = conn.prepare_cached("INSERT OR IGNORE INTO unnamed VALUES(?1,?2)")?;
        let mut names = conn.prepare_cached("INSERT OR IGNORE INTO names VALUES(?1,?2,?3,?4)")?;
        let mut rows = HashSet::new();
        let mut used = None;
        let mut placed = false;
        let mut first_misplaced = None;
        for record in &doc.occurrences {
            let site = wire::Occurrence::decode(record.clone())?;
            if site.symbol.is_empty() {
                continue;
            }
            let place = site.bounds()?;
            let [mut line, mut a, mut end, mut b] = place;
            if let Some(starts) = &starts {
                let shown = |line, at| {
                    dotnet::shown(starts, line, at)
                        .ok_or(Mismatch("SCIP position outside the line"))
                };
                ((line, a), (end, b)) = (shown(line, a)?, shown(end, b)?);
            }
            let (Some((first, i)), Some((last, j))) =
                (source.column(line, a)?, source.column(end, b)?)
            else {
                // Line zero: a list of uses lacks something in this file.
                let sym = self.intern(site.symbol)?;
                missing.execute(params![id, sym])?;
                if site.roles & 1 != 0 {
                    self.unread.push(sym);
                }
                continue;
            };
            let def = site.roles & 1 != 0;
            let module = display::module(&site.symbol);
            // No name is on several lines.
            let word = if end == line {
                &source.lines[line][i..j]
            } else {
                ""
            };
            if word.len() > 512
                || word.chars().any(char::is_whitespace)
                || !word.chars().any(|c| c.is_alphanumeric() || c == '_')
            {
                // An operator, or "Style as S" in an import. rust-analyzer
                // also puts an operator on the spaces around it, and a module
                // on its whole file. Those are no uses.
                let mut rows = line..=end;
                let written = |row: usize| {
                    let text = source.lines[row];
                    let from = if row == line { i } else { 0 };
                    let to = if row == end { j } else { text.len() };
                    !text[from..to].trim().is_empty()
                };
                if !def && rows.any(written) {
                    missing.execute(params![id, self.intern(site.symbol)?])?;
                } else if def && module && (line, a) == (0, 0) {
                    // The file is the module. An empty span stands for it, as
                    // in an answer of the parser.
                    let sym = self.intern(site.symbol)?;
                    self.symbols[sym].file = Some(id);
                    let first = clipped(source.lines[0].trim(), 256);
                    lines.execute(params![id, 1, first])?;
                    named.execute(params![id, 1, 1, 0, sym, true])?;
                }
                continue;
            }
            // "import a.b" names a and a.b, each at its own word. A relative
            // name is left whole, and so to the parser.
            let (mut first, mut word) = (first, word);
            while let Some((before, rest)) = word.split_once('.')
                && (module && word.is_ascii() && !before.is_empty())
            {
                if let Some(key) = display::outer_module(&site.symbol, rest) {
                    let (sym, to) = (self.intern(key)?, first + before.len());
                    named.execute(params![id, line + 1, first + 1, to, sym, false])?;
                }
                (first, word) = (first + before.len() + 1, rest);
            }
            let property = self.typescript && site.symbol.ends_with(':');
            let derive = site.symbol.starts_with("rust-analyzer ") && site.symbol.ends_with(':');
            let local = site.symbol.starts_with("local ");
            // It has no place where a namespace is defined.
            let unsure = |places: &HashSet<_>| places.contains(&place);
            if self.dotnet
                && (site.symbol.ends_with('/')
                    || self.differing.get(&doc.relative_path).is_some_and(unsure))
            {
                continue;
            }
            let site_type = site.symbol.ends_with('#');
            let sym = self.intern(site.symbol)?;
            let evidence = &mut self.symbols[sym];
            let mut name = spelling(word);
            if self.typescript {
                name = name.trim_matches(['\'', '"']);
            }
            // "models" is django.db.models, and "crate" the crate around it.
            let known = evidence.name();
            let whole = known.strip_suffix(name).is_some_and(|s| s.ends_with('.'));
            let known = (module && (whole || word == "crate")).then(|| known.to_owned());
            name = known.as_deref().unwrap_or(name);
            // scip-typescript links the class name in "new Rows()" to the
            // constructor keyword. scip-java declares every constructor,
            // implicit ones too, on the class name. Only accept the owner.
            let constructor = evidence.display.terminal.as_str();
            if matches!(constructor, "<constructor>" | "<init>")
                && (def && name == "constructor" || evidence.display.owner.as_deref() == Some(word))
            {
                name = if constructor == "<init>" {
                    "<init>"
                } else {
                    "<constructor>"
                };
            }
            let part = self.dotnet && def && source.lines[line][..i].contains("partial ");
            evidence.part |= part;
            // The type parameters of a class are others in each of its files, and
            // "new(1)" can use a constructor that is declared with its class.
            let rest = source.lines[line][j..].split(['{', ':']).next();
            let primary = self.dotnet && def && site_type && rest.is_some_and(|r| r.contains('('));
            if part && local || primary {
                missing.execute(params![id, sym])?;
            }
            if self.dotnet && def && !local {
                let after = source.lines[line][j..].strip_prefix('<');
                let list = after.and_then(|t| Some(t.split_once('>')?.0));
                let arity = list.map_or(0, |t| t.matches(',').count() + 1);
                let other = site_type && evidence.arity.replace(arity).is_some_and(|n| n != arity);
                evidence.alone |= other || !part;
            }
            // The same in C#, where an attribute also leaves out the end of its name.
            let owner = evidence.display.owner.as_deref().unwrap_or_default();
            let short = !def && owner.strip_suffix("Attribute") == Some(name);
            if self.dotnet && constructor == ".ctor" && (owner == name || short) {
                if !def {
                    // In an attribute, which uses the class too.
                    names.execute(params![id, 0, 0, owner])?;
                }
                name = ".ctor";
            }
            // A member that has a symbol of its file only, such as a field in
            // "A & { field: string }", has none at all where others use it.
            if self.typescript && !def && local && !evidence.described {
                unnamed.execute(params![name, id])?;
            }
            let mut expanded = false;
            if def && !supplied {
                // Some exporters (including scip-typescript) omit both
                // source and display name. A descriptor with a different
                // name might be synthetic. Don't make it a jump target.
                let terminal = spelling(&evidence.display.terminal);
                // Object literal properties are meta descriptors with a
                // decimal counter appended to the declared property name.
                let numbered = property
                    && terminal
                        .strip_prefix(name)
                        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
                let unnamed = evidence.name.is_empty();
                let differs = if unnamed {
                    !terminal.is_empty() && terminal != name && !numbered
                } else {
                    name != evidence.name
                };
                // scip-clang gives a local no name, and puts one that a macro
                // declares on the macro's word. That is not what it is called.
                let nameless = unnamed && terminal.is_empty();
                if differs || nameless {
                    if used.is_none() && !self.macros.is_empty() {
                        used = Some(expansions(&doc.occurrences)?);
                    }
                    let here = used.as_ref().and_then(|m| m.get(&[line, a, end, b]));
                    let mut here = here.into_iter().flatten();
                    expanded = here.any(|p| {
                        let found = self.macros.get(p);
                        found.is_some_and(|m| m.word == word && !(nameless && m.own))
                    });
                }
                if differs && !unnamed {
                    self.withheld.entry(id).or_insert(line + 1);
                }
                if differs {
                    if !expanded && unnamed {
                        continue;
                    }
                    if !expanded && self.built {
                        self.misplaced.push(sym);
                        // rust-analyzer names the function of a derive macro
                        // after the macro. Nothing is wrong there.
                        if !derive {
                            self.reported.entry(id).or_insert(line + 1);
                        }
                        first_misplaced.get_or_insert(line + 1);
                        continue;
                    }
                    if !expanded {
                        Err(Mismatch("SCIP definition differs from the snapshot"))
                            .with_context(|| format!("line {}", line + 1))?;
                    }
                }
                placed |= !differs && !nameless;
            }
            if previous != Some(line) {
                lines.execute(params![
                    id,
                    line + 1,
                    clipped(source.lines[line].trim(), 256)
                ])?;
                previous = Some(line);
            }
            if def && !expanded {
                if self.clang && !evidence.primary {
                    // The "<" can be on a later line. After a comment inside
                    // one, take the cautious answer.
                    let more = source.lines[line + 1..].iter().copied();
                    let after = std::iter::once(&source.lines[line][j..]).chain(more);
                    let mut after = after.map(str::trim_start);
                    let next = after.find(|text| !text.is_empty() && !text.starts_with("//"));
                    let special = |text: &str| text.starts_with('<') || text.starts_with("/*");
                    evidence.primary = !next.is_some_and(special);
                }
                if evidence.name.is_empty() {
                    self.strings.charge(name.len())?;
                    evidence.rename(name.to_owned());
                }
                if evidence.declaration.is_empty() {
                    let declaration = clipped(source.lines[line].trim(), 512);
                    self.strings.charge(declaration.len())?;
                    evidence.declaration = declaration.to_owned();
                }
            }
            if expanded {
                evidence.expanded = true;
            } else if !supplied {
                let known = evidence.name();
                evidence.differs |= !known.is_empty() && known != name;
                evidence.used = true;
            }
            // Empty: a macro's name, decided on once all definitions are in.
            let check = (!supplied).then_some(if expanded { "" } else { name });
            let note = (!site.documentation.is_empty()).then(|| docs(&site.documentation));
            put.execute(params![
                id,
                line + 1,
                first + 1,
                last,
                sym,
                def,
                check,
                note
            ])?;
            rows.insert(place[0]);
        }
        if self.dotnet {
            let words = dotnet::words(text, dotnet::odd(text));
            if let Some(conditional) = &mut self.conditional {
                dotnet::conditional(text, &words, Some(&rows), conditional);
            }
            for (row, at, name) in words {
                // As the first column of a site.
                let line = source.lines.get(row).and_then(|l| l.get(..at));
                let column = line.map_or(0, |l| l.chars().count() + 1);
                names.execute(params![id, row + 1, column, name])?;
                if dotnet::argument(&source.lines, row, at + name.len()) {
                    names.execute(params![id, row + 1, column, format!("{name}:")])?;
                }
            }
        }
        // With no definition in its place, the uses are not to be trusted
        // either, and a list must not count this file as read.
        if let (Some(line), false) = (first_misplaced, placed) {
            Err(Mismatch("SCIP definition differs from the snapshot"))
                .with_context(|| format!("line {line}"))?;
        }
        Ok(())
    }
}

pub(super) struct Stats {
    pub paths: Vec<String>,
    pub tool: String,
    pub documents: usize,
    pub occurrences: usize,
    pub skipped: Vec<String>,
    /// Where files that were kept have a name left to the parser. At most ten,
    /// and how many more there are.
    pub misplaced: Vec<String>,
}

pub(super) fn read_index(file: impl Read, size: u64, limit: &Limit) -> Result<Bytes> {
    limit.count(size)?;
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(limit.ceiling as u64 + 1)
        .read_to_end(&mut bytes)?;
    limit.count(bytes.len() as u64)?;
    Ok(bytes.into())
}

/// An indexer names files from the directory it ran in, and can reach
/// siblings of it. None is a file outside the repository.
fn rebase(project: &str, mut path: &str) -> Option<String> {
    if project == "." {
        return Some(path.to_owned());
    }
    let mut base = project;
    while let Some(rest) = path.strip_prefix("../") {
        path = rest;
        base = (base != ".").then(|| parent(base))??;
    }
    Some(if base == "." {
        path.to_owned()
    } else {
        format!("{base}/{path}")
    })
}

/// Code that cgo writes into Go's build cache, such as a0/a01f…-d. The name is
/// a hash of its content, so it never changes.
fn go_cache(path: &str) -> bool {
    let mut parts = path.rsplit('/');
    let name = parts.next().and_then(|name| name.strip_suffix("-d"));
    name.is_some_and(|hash| {
        hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && parts.next() == Some(&hash[..2])
    })
}

fn saved_source(entry: &Entry) -> bool {
    matches!(entry.mode, 0o100644 | 0o100755) && !entry.unavailable()
}

pub(super) fn compile(
    path: &Path,
    (root, project): (&Path, &str),
    built: bool,
    reader: &Reader,
    snapshot: &Snapshot,
    conn: &mut Connection,
    limits: &[Limit; 4],
) -> Result<Stats> {
    let reader = &reader.of_many();
    ensure!(
        path.is_absolute(),
        "Give an absolute path to a local SCIP file"
    );
    let file = File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .context("Cannot open the SCIP file")?;
    let metadata = file.metadata()?;
    ensure!(metadata.is_file(), "Give a regular SCIP file");
    let bytes = read_index(file, metadata.len(), &limits[0])?;
    let index = wire::read(bytes, limits).context("Cannot read SCIP")?;
    // A project inside another can be one that the configuration leaves out.
    // An index that says so keeps it from being built again and again.
    ensure!(
        !index.documents.is_empty() || built && project != ".",
        "No documents in this SCIP index"
    );
    let dotnet = index.tool == "scip-dotnet";
    let mut input = Documents::new();
    let (mut unsure, mut differing) = (HashSet::new(), HashMap::<_, HashSet<_>>::new());
    let mut skipped = Vec::new();
    let mut paths = Vec::new();
    // By file. scip-dotnet writes one project after the other, and MSBuild adds a
    // file to each that names its framework.
    let mut frameworks = BTreeMap::<String, BTreeSet<String>>::new();
    let mut block = vec![];
    let platforms = if dotnet {
        dotnet::platforms(&index.documents)?
    } else {
        HashMap::new()
    };
    for (path, data) in index.documents {
        if dotnet && let Some(framework) = dotnet::framework(&path, &platforms) {
            for path in block.drain(..) {
                let all = frameworks.entry(path).or_default();
                all.insert(framework.clone());
            }
        }
        let Some(path) = rebase(project, &path) else {
            skipped.push(format!("{path}: outside the repository"));
            continue;
        };
        if index.tool == "scip-go" && go_cache(&path) {
            continue;
        }
        // Source that a package brought or that MSBuild generated for each project.
        // Two projects can also compile one file. The first one answers for it.
        let generated = |path: &str| {
            path.starts_with("../")
                || path.split('/').any(|d| d == "obj") && !snapshot.files().contains_key(path)
        };
        if dotnet && generated(&path) {
            continue;
        }
        if dotnet {
            block.push(path.clone());
        }
        if dotnet && let Some((_, first)) = input.get(&path) {
            let (places, symbols) = dotnet::differ(first, &data)?;
            unsure.extend(symbols);
            differing.entry(path).or_default().extend(places);
            continue;
        }
        ensure!(
            !path.starts_with("../"),
            "The index has a file outside the repository, {}. Leave it out, such as by removing a \
             reference to its project, or open a directory that holds both. Then build again.",
            rvw_git::diagnostic(&path)
        );
        ensure!(
            !path.is_empty()
                && path.len() <= 4096
                && !path.contains(['\\', '\0'])
                && !path.split('/').any(|p| matches!(p, "" | "." | "..")),
            "Invalid relative path in SCIP"
        );
        paths.push(path.clone());
        // Indexers also export generated files, such as C# obj/ sources.
        // The reader cannot show what the snapshot does not hold.
        let Some(entry) = snapshot.files().get(&path).filter(|e| saved_source(e)) else {
            skipped.push(format!("{path}: not a saved source file in this snapshot"));
            continue;
        };
        ensure!(
            input.insert(path, (entry.size, data)).is_none(),
            "Duplicate SCIP document"
        );
    }
    let several = frameworks.values().collect::<HashSet<_>>().len() > 1;
    // Maintain uses incrementally so SQLite never sorts the entire index in memory.
    // Build in a private scratch file. Only a completed transaction is published.
    conn.execute_batch("PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA cache_size=-4096;
        CREATE TABLE attachment AS SELECT hex(randomblob(16)) AS id;
        CREATE TABLE globals(id INTEGER PRIMARY KEY, symbol TEXT UNIQUE);
        CREATE TABLE files(id INTEGER PRIMARY KEY,path TEXT UNIQUE,skipped INTEGER DEFAULT 0,parser INTEGER DEFAULT 0);
        CREATE TABLE symbols(id INTEGER PRIMARY KEY,signature TEXT,help TEXT,origin TEXT,name TEXT,owner TEXT,fallback_path TEXT,elsewhere INTEGER);
        CREATE TABLE excerpts(file INTEGER,line INTEGER,preview TEXT,PRIMARY KEY(file,line)) WITHOUT ROWID;
        CREATE TABLE sites(file INTEGER,line INTEGER,col INTEGER,last INTEGER,sym INTEGER,def INTEGER,word TEXT,note TEXT,
            PRIMARY KEY(file,line,col,last,sym)) WITHOUT ROWID;
        CREATE TEMP TABLE names(file INTEGER,line INTEGER,col INTEGER,name TEXT,PRIMARY KEY(file,line,col,name)) WITHOUT ROWID;
        CREATE TEMP TABLE builds(path TEXT PRIMARY KEY,framework TEXT) WITHOUT ROWID;
        CREATE TABLE unnamed(name TEXT,file INTEGER,PRIMARY KEY(name,file)) WITHOUT ROWID;
        CREATE INDEX missing ON sites(sym) WHERE line=0;
        CREATE INDEX uses ON sites(sym,def DESC,file,line,col);")?;
    let transaction = conn.transaction()?;
    let mut import = Import {
        modules: if index.tool == "scip-go" {
            super::packages::go_modules(root, reader, snapshot)?
        } else {
            HashMap::new()
        },
        typescript: index.tool == "scip-typescript",
        python: index.tool == "scip-python",
        clang: index.tool == "scip-clang",
        java: index.tool == "scip-java",
        dotnet,
        // Clang counts bytes. scip-python is JavaScript and counts as that does,
        // which is also how Java and .NET do.
        unsure,
        conditional: (dotnet && several).then(HashMap::new),
        differing,
        encoding: match index.tool.as_str() {
            "scip-clang" => 1,
            "scip-python" | "scip-java" | "scip-dotnet" => 2,
            _ => 0,
        },
        limit: &limits[2],
        macros: macros(&input, reader, snapshot)?,
        built,
        misplaced: Vec::new(),
        unread: Vec::new(),
        withheld: BTreeMap::new(),
        reported: BTreeMap::new(),
        strings: Strings::default(),
        globals: HashMap::new(),
        locals: HashMap::new(),
        symbols: Vec::new(),
    };
    for external in index.external {
        import.describe(wire::Symbol::decode(external)?, true)?;
    }
    if dotnet {
        // Not the number of a file: no place in a page can be listed.
        let mut names = transaction.prepare("INSERT OR IGNORE INTO names VALUES(-1,0,0,?1)")?;
        let page = |path: &str| path.ends_with(".razor") || path.ends_with(".cshtml");
        let mut words = HashSet::new();
        texts(project, reader, snapshot, page, |text| {
            let found = dotnet::words(text, true).into_iter();
            words.extend(found.map(|w| w.2.to_owned()));
        })?;
        for word in words {
            names.execute([word])?;
        }
    }
    if let Some(conditional) = &mut import.conditional {
        // Source that only other builds have.
        let left_out = |path: &str| path.ends_with(".cs") && !input.contains_key(path);
        texts(project, reader, snapshot, left_out, |text| {
            let words = dotnet::words(text, dotnet::odd(text));
            dotnet::conditional(text, &words, None, conditional);
        })?;
        let mut build = transaction.prepare("INSERT INTO builds VALUES(?1,?2)")?;
        for (path, frameworks) in &frameworks {
            let all: Vec<_> = frameworks.iter().cloned().collect();
            build.execute(params![path, all.join(" ")])?;
        }
    }
    let documents = input.len() + skipped.len();
    let mut entries = input.into_iter().peekable();
    let mut id = 0;
    while entries.peek().is_some() {
        let batch = batch(&mut entries, reader);
        let blobs = contents(&batch, reader, snapshot)?;
        for ((name, (size, record)), bytes) in batch.into_iter().zip(blobs) {
            // The reader returns None for saved regular blobs over its read limit.
            let Some(bytes) = bytes else {
                // Line zero records presence only. No excerpt, so it cannot appear
                // in a use list. Never trust coordinates in a blob we cannot read.
                transaction.execute(
                    "INSERT INTO files(id,path,skipped) VALUES(?,?,1)",
                    params![id, name],
                )?;
                let mut mark = transaction.prepare(
                    "INSERT INTO sites VALUES(?,0,1,1,?,?,NULL,NULL)
                    ON CONFLICT DO UPDATE SET def=max(def,excluded.def)",
                )?;
                for raw in wire::Document::decode(record)?.occurrences {
                    let site = wire::Occurrence::decode(raw)?;
                    if !site.symbol.is_empty() && !site.symbol.starts_with("local ") {
                        mark.execute(params![id, import.intern(site.symbol)?, site.roles & 1])?;
                    }
                }
                id += 1;
                skipped.push(format!(
                    "{name}: {size} bytes, over the {} that an index reads. Too large for navigation. Definitions open at the top of this file.",
                    reader.budgets().diff_bytes
                ));
                continue;
            };
            // Old source and tests of encodings. The columns would not fit.
            let Ok(text) = std::str::from_utf8(&bytes) else {
                skipped.push(format!("{name}: not UTF-8 text"));
                continue;
            };
            let mut doc = wire::Document::decode(record)?;
            doc.relative_path.clone_from(&name);
            match import.document(&transaction, id, doc, text) {
                Ok(()) => id += 1,
                Err(e) if e.downcast_ref::<Mismatch>().is_some() => {
                    // The reader numbers files by position, so the next
                    // document takes this id.
                    import.withheld.remove(&id);
                    import.reported.remove(&id);
                    transaction.execute_batch(&format!(
                        "DELETE FROM sites WHERE file={id}; DELETE FROM excerpts WHERE file={id};
                        DELETE FROM unnamed WHERE file={id}; DELETE FROM files WHERE id={id};"
                    ))?;
                    skipped.push(format!("{name}: {e:#}"));
                }
                Err(e) => return Err(e.context(format!("SCIP document {name:?}"))),
            }
        }
    }
    super::within(limits)?;
    // The places left could be the wrong ones. The parser answers for the name.
    for sym in &import.misplaced {
        transaction.execute("DELETE FROM sites WHERE sym=?", [sym])?;
    }
    // Any definition left would look like the only one.
    for sym in &import.unread {
        transaction.execute(
            "DELETE FROM sites WHERE sym=?1 AND EXISTS (SELECT 1 FROM sites WHERE sym=?1 AND def=1)",
            [sym],
        )?;
    }
    for (short, module) in import.uncertain_modules() {
        transaction.execute("DELETE FROM sites WHERE sym=? AND def=0", [short])?;
        transaction.execute(
            "INSERT OR IGNORE INTO sites VALUES(?1,0,1,1,?2,0,NULL,NULL)",
            params![import.symbols[module].file, module],
        )?;
    }
    if dotnet {
        // Box and Box<T> have one symbol, and so have two classes named Program in one
        // solution. The index does not say which one is meant.
        let shared: Vec<usize> = transaction
            .prepare("SELECT sym FROM sites WHERE def=1 AND line>0 GROUP BY sym HAVING count(*)>1")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut leave =
            transaction.prepare("DELETE FROM sites WHERE sym=?1 AND def<=?2 AND line>0")?;
        let shared = shared.into_iter().filter(|&id| import.symbols[id].alone);
        let branches = import.unsure.iter().filter_map(|s| import.globals.get(s));
        for sym in shared.chain(branches.copied()) {
            leave.execute(params![sym, true])?;
        }
        // Only a named argument chooses an overload. In the method it is right.
        let mut arguments = transaction.prepare(
            "DELETE FROM sites WHERE sym=? AND def=0 AND EXISTS (SELECT 1 FROM names n
            WHERE n.file=sites.file AND n.line=sites.line AND n.col=sites.col AND n.name LIKE '%:')",
        )?;
        for (sym, method, definitions) in import.wrong_overloads() {
            if definitions || method {
                leave.execute(params![sym, definitions])?;
            } else {
                arguments.execute([sym])?;
            }
        }
        // The property of a record and its parameter are one name to a reader.
        let records: HashMap<_, _> = import.record_properties().into_iter().collect();
        for (property, parameter) in &records {
            transaction.execute(
                "UPDATE OR IGNORE sites SET sym=?2 WHERE sym=?1",
                [property, parameter],
            )?;
        }
        // A use in a project for another framework can be of another build. It has other
        // overloads, another number for this one, or another branch of an #if.
        let mut other = transaction.prepare(
            "DELETE FROM sites WHERE sym=?1 AND def=0 AND line>0 AND file NOT IN (
                SELECT f.id FROM files f JOIN builds b ON b.path=f.path WHERE b.framework IN (
                    SELECT b.framework FROM sites s JOIN files f ON f.id=s.file
                    JOIN builds b ON b.path=f.path WHERE s.sym=?1 AND s.def=1))",
        )?;
        let own = import.globals.iter();
        for (key, sym) in own.filter(|(key, _)| key.starts_with(dotnet::OWN)) {
            let found = import.conditional.as_ref();
            let found = found.and_then(|all| all.get(&dotnet::member(key)));
            // Only methods have a number that code can change which the index has.
            if found.is_some_and(|left_out| *left_out || dotnet::overload(key).is_some()) {
                other.execute([records.get(sym).unwrap_or(sym)])?;
            }
        }
        // The compiler makes other members too, and so do source generators. The
        // parser may know what they are.
        let known = import.globals.iter();
        // "value" in a setter has no declaration, and is no other thing of this name.
        let setter = |key: &str| key.contains("#set_") && key.ends_with(".(value)");
        let known = known.filter(|(key, _)| !key.starts_with(dotnet::OWN) || setter(key));
        let known: HashSet<_> = known.map(|(_, &id)| id).collect();
        let undefined: Vec<usize> = transaction
            .prepare("SELECT sym FROM sites GROUP BY sym HAVING max(def)=0")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for sym in undefined.into_iter().filter(|id| !known.contains(id)) {
            leave.execute(params![sym, true])?;
        }
    }
    for sym in import.elsewhere() {
        transaction.execute("UPDATE sites SET def=0 WHERE sym=?", [sym])?;
        import.symbols[sym].declaration.clear();
    }
    let mut differing = Vec::new();
    let mut expanded = Vec::new();
    {
        // A size-limited export can retain uses but omit the declaring
        // document. Distinguish packages represented in the export from
        // dependencies mentioned only by reference.
        let mut packages = HashMap::<_, HashSet<_>>::new();
        for (key, &id) in &import.globals {
            let symbol = &import.symbols[id];
            if (symbol.described || !symbol.declaration.is_empty())
                && let Some((scheme, package)) = display::package(key)
            {
                packages.entry(scheme).or_default().insert(package);
            }
        }
        let directories = if import.typescript {
            Some(Directories::new(reader, snapshot, root, project)?)
        } else {
            None
        };
        let mut save = transaction.prepare("INSERT INTO globals VALUES(?,?)")?;
        for (key, &id) in &import.globals {
            save.execute(params![id, key])?;
            let symbol = &mut import.symbols[id];
            // A references-only export can still name the missing file.
            // Otherwise a matching declaration spelling alone is insufficient.
            symbol.external |= match display::package(key) {
                Some((scheme, package)) if packages.contains_key(scheme) => {
                    !packages[scheme].contains(package)
                }
                _ => symbol.display.file.is_empty(),
            };
            // Another project of this repository can own the declaration.
            let file = &mut symbol.display.file;
            if let Some(path) = directories
                .as_ref()
                .and_then(|d| d.file(snapshot, key, file))
            {
                *file = format!("/{path}/");
                symbol.external = false;
            }
        }
        let mut write =
            transaction.prepare("INSERT INTO symbols VALUES(?1,?2,?3,?4,?5,?6,?7,?8)")?;
        for (id, mut sym) in import.symbols.into_iter().enumerate() {
            if sym.differs && !sym.name().is_empty() {
                differing.push((id, sym.name().to_owned()));
            }
            if sym.expanded {
                expanded.push(id);
            }
            // A producer can reuse one symbol for multiple targets, such as
            // a library and a test crate. Never present the last one as fact.
            if sym.conflicting {
                sym.help.clear();
                sym.signature.clear();
            }
            let sig = if sym.signature.is_empty() {
                &sym.declaration
            } else {
                &sym.signature
            };
            write.execute(params![
                id,
                sig,
                sym.help,
                sym.display.origin,
                sym.name(),
                sym.display.owner,
                (!sym.external).then_some(&sym.display.file),
                sym.elsewhere
            ])?;
        }
    }
    {
        // Every place left out here is one that a list of uses lacks. Some are
        // none: scip-python takes an attribute of a class with __slots__ for
        // the class. Nothing in the export tells those from an alias.
        let mut mark =
            transaction.prepare("INSERT OR IGNORE INTO sites VALUES(?1,0,1,1,?2,0,NULL,NULL)")?;
        // A rename or re-export may have a different spelling. Without embedded
        // source text we cannot verify such a use, so leave it to the parser.
        let mut leave = transaction
            .prepare("DELETE FROM sites WHERE sym=?1 AND word<>'' AND word<>?2 RETURNING file")?;
        for (sym, name) in &differing {
            let files = leave.query_map(params![sym, name], |row| row.get(0))?;
            for file in files.collect::<rusqlite::Result<HashSet<usize>>>()? {
                mark.execute([file, *sym])?;
            }
        }
        // A definition from a macro is a choice beside one that has the name, so
        // that the other does not look like the only one. It is no target alone.
        let mut leave = transaction.prepare(
            "DELETE FROM sites WHERE sym=?1 AND word='' AND NOT EXISTS (
            SELECT 1 FROM sites WHERE sym=?1 AND def=1 AND word IS NOT '') RETURNING file",
        )?;
        for sym in expanded {
            let files = leave.query_map([sym], |row| row.get(0))?;
            for file in files.collect::<rusqlite::Result<HashSet<usize>>>()? {
                mark.execute([file, sym])?;
            }
        }
    }
    if dotnet {
        // It never records the use of a constructor.
        transaction.execute_batch(
            "INSERT OR IGNORE INTO unnamed SELECT name,file FROM names n WHERE NOT EXISTS (
                SELECT 1 FROM sites s WHERE s.file=n.file AND s.line=n.line AND s.col=n.col);
            INSERT OR IGNORE INTO unnamed SELECT '.ctor',id FROM files; DROP TABLE names;
            DELETE FROM sites WHERE sym IN (SELECT id FROM globals
                WHERE symbol GLOB 'scip-dotnet nuget . . *[#]set_*.(value)');",
        )?;
        // A name without an answer can be a use of anything that is called so. A
        // parameter has uses in another file only as the name of an argument. Members
        // of an extension block have a symbol of their file, but are used elsewhere.
        transaction.execute(
            "WITH members AS (SELECT id FROM symbols WHERE help GLOB '*.extension[(<]*')
            INSERT OR IGNORE INTO sites SELECT d.file,0,1,1,d.sym,0,NULL,NULL
            FROM sites d JOIN symbols s ON s.id=d.sym LEFT JOIN globals g ON g.id=d.sym
            WHERE d.def=1 AND d.line>0 AND (
                EXISTS (SELECT 1 FROM unnamed WHERE name=s.name AND file=d.file)
                OR (g.id IS NOT NULL OR d.file IN (
                    SELECT file FROM sites WHERE def=1 AND sym IN members))
                AND EXISTS (SELECT 1 FROM unnamed WHERE name=s.name||iif(
                    ifnull(g.symbol,')') LIKE '%)' AND s.id NOT IN members,':','')))",
            [],
        )?;
    }
    // A file with a definition that differs can still hold choices for names
    // elsewhere. When none of its own has an answer, it is not covered.
    for (id, line) in import.withheld {
        let mut leave = transaction.prepare_cached(
            "UPDATE files SET parser=1 WHERE id=?1 AND NOT EXISTS (
            SELECT 1 FROM sites JOIN symbols s ON s.id=sym
            WHERE file=?1 AND line>0 AND last>0 AND word IS NOT '' AND s.name<>'') RETURNING path",
        )?;
        let mut found = leave.query([id])?;
        if let Some(row) = found.next()? {
            import.reported.remove(&id);
            let path: String = row.get(0)?;
            skipped.push(format!(
                "{path}: line {line}: SCIP definition differs from the snapshot"
            ));
        }
    }
    let mut misplaced = Vec::new();
    for (id, line) in import.reported.iter().take(10) {
        let path: String =
            transaction.query_row("SELECT path FROM files WHERE id=?", [id], |r| r.get(0))?;
        misplaced.push(format!("{path}: line {line}"));
    }
    if let more @ 1.. = import.reported.len() - misplaced.len() {
        misplaced.push(format!("and {more} more"));
    }
    let occurrences: usize =
        transaction.query_row("SELECT count(*) FROM sites WHERE line>0", [], |row| {
            row.get(0)
        })?;
    if let (0, Some(first)) = (occurrences, skipped.first()) {
        anyhow::bail!(
            "No SCIP document matches this snapshot. The first: {first}. Paths in an index start at the directory it was made in, which has to be the repository's root."
        );
    }
    ensure!(
        occurrences > 0 || documents == 0,
        "No usable SCIP names in this snapshot"
    );
    transaction.commit()?;
    Ok(Stats {
        paths,
        tool: clipped(&index.tool, 128).into(),
        documents: documents - skipped.len(),
        occurrences,
        skipped,
        misplaced,
    })
}

#[cfg(test)]
mod tests;
