//! Finds declarations by a part of their name. It reads the names where the index
//! has them, so that there is no second copy of all names in memory.
use super::{Definition, File, Index, Span, Symbols, extract::Symbol, resolve};
use crate::Grammar;
use serde::Serialize;
use std::{
    cmp::{Ordering, Reverse},
    collections::HashSet,
};

#[derive(Debug, Serialize)]
pub struct Found<'a> {
    /// With what it is inside of, as in `SessionStore.load`.
    pub name: String,
    /// The characters of `name` that match, by position.
    pub marks: Vec<u32>,
    pub kind: &'static str,
    pub path: &'a str,
    #[serde(flatten)]
    pub span: Span,
    /// Only the base of the comparison has it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
}

/// What a declaration is inside of. For the members of a class that the index reads as
/// a function, it only knows the namespace around that.
fn owner<'a>(symbols: &'a Symbols, d: &'a Definition) -> Option<&'a str> {
    let own = d.owner.as_deref().filter(|owner| !owner.is_empty());
    if symbols.cpp.exported.is_empty() {
        return own;
    }
    let byte = symbols.names[d.pos as usize].byte;
    let classes = symbols.cpp.exported.iter();
    let around = classes.filter(|class| class.body.contains(&byte));
    let class = around.min_by_key(|class| class.body.len());
    let class = class.filter(|class| own.is_none() || own == class.namespace.as_deref());
    class.map(|class| &*class.name).or(own)
}

struct Term {
    word: Vec<char>,
    // The same in bytes, for the first look at each name.
    bytes: Option<Vec<u8>>,
    sensitive: bool,
    prefix: bool,
    suffix: bool,
    exclude: bool,
    // Letter for letter.
    literal: bool,
}

impl Term {
    /// `'word`, `^word`, `word$` and `!word` mean what they do in *Find a file*.
    fn new(raw: &str) -> Self {
        let marked = |raw: &mut &str, mark: char| {
            let rest = raw.strip_prefix(mark).filter(|rest| !rest.is_empty());
            *raw = rest.unwrap_or(raw);
            rest.is_some()
        };
        let mut word = raw;
        let exclude = marked(&mut word, '!');
        let prefix = marked(&mut word, '^');
        let exact = !prefix && marked(&mut word, '\'');
        let end = word
            .strip_suffix('$')
            .filter(|rest| !rest.is_empty() && !exact);
        let suffix = end.is_some();
        let word = end.unwrap_or(word);
        Self {
            word: word.chars().collect(),
            bytes: word.is_ascii().then(|| word.into()),
            sensitive: word.chars().any(|c| lower(c) != c),
            prefix,
            suffix,
            exclude,
            literal: prefix || suffix || exact || exclude,
        }
    }
    fn is(&self, c: char, wanted: char) -> bool {
        c == wanted || !self.sensitive && lower(c) == wanted
    }
    /// Whether its letters are there in this order.
    fn within(&self, parts: [&str; 3]) -> bool {
        let Some(bytes) = &self.bytes else {
            let mut text = parts.into_iter().flat_map(str::chars);
            return (self.word.iter()).all(|&wanted| text.any(|c| self.is(c, wanted)));
        };
        let mut j = 0;
        for part in parts {
            for &b in part.as_bytes() {
                if b == bytes[j] || !self.sensitive && b.to_ascii_lowercase() == bytes[j] {
                    j += 1;
                    if j == bytes.len() {
                        return true;
                    }
                }
            }
        }
        false
    }
}

fn lower(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    c.to_lowercase().next().unwrap_or(c)
}

/// The best place of each letter so far, and what it is worth.
#[derive(Clone, Copy)]
struct Hit {
    at: usize,
    score: i32,
    run: i32,
    prev: u32,
}
const NONE: u32 = u32::MAX;

/// Whether a word starts at a letter, which then counts for more.
fn bonus(text: &[char], base: usize, at: usize) -> i32 {
    let Some(before) = at.checked_sub(1).map(|i| text[i]) else {
        return 10;
    };
    let c = text[at];
    if at == base {
        9
    } else if !before.is_alphanumeric() {
        8
    } else if before.is_ascii_lowercase() && c.is_ascii_uppercase()
        || !before.is_ascii_digit() && c.is_ascii_digit()
    {
        7
    } else {
        0
    }
}

/// The same worth as in *Find a file* (`best` in `fuzzy.ts`), with the name in the place
/// of the last part of a path.
fn best(text: &[char], base: usize, term: &Term, hits: &mut Vec<Hit>) -> Option<Hit> {
    hits.clear();
    let mut row = 0..0;
    let mut winner = None;
    for (j, &wanted) in term.word.iter().enumerate() {
        let start = hits.len();
        let (mut k, mut gap) = (row.start, None::<usize>);
        winner = None;
        for at in j..text.len() {
            if !term.is(text[at], wanted)
                || term.prefix && at != j && at != base + j
                || term.suffix && at + term.word.len() != text.len() + j
            {
                continue;
            }
            while k < row.end && hits[k].at + 1 < at {
                let worth = |h: Hit| h.score + h.at as i32;
                if gap.is_none_or(|g| worth(hits[k]) > worth(hits[g])) {
                    gap = Some(k);
                }
                k += 1;
            }
            let bonus = bonus(text, base, at);
            let mut hit = Hit {
                at,
                score: 16 + 2 * bonus + if at >= base { 4 } else { 0 },
                run: bonus,
                prev: NONE,
            };
            if j > 0 {
                hit.score = i32::MIN;
                if let Some(g) = gap.filter(|_| !term.literal) {
                    hit.score = hits[g].score + 16 + bonus - 3 - (at - hits[g].at - 2) as i32;
                    hit.prev = g as u32;
                }
                if k < row.end && hits[k].at + 1 == at {
                    let before = hits[k];
                    let run = if bonus >= 8 && bonus > before.run {
                        bonus
                    } else {
                        before.run
                    };
                    let score = before.score + 16 + run.max(bonus).max(4);
                    if score >= hit.score {
                        hit = Hit {
                            at,
                            score,
                            run,
                            prev: k as u32,
                        };
                    }
                }
                if hit.prev == NONE {
                    continue;
                }
            }
            hits.push(hit);
            if winner.is_none_or(|w: Hit| hit.score > w.score) {
                winner = Some(hit);
            }
        }
        winner?;
        row = start..hits.len();
    }
    winner
}

struct Query {
    terms: Vec<Term>,
    separator: &'static str,
}

impl Query {
    /// The separator of one language in what is typed is that of any other.
    fn new(text: &str, separator: &'static str) -> Self {
        let text = text.replace("->", ".").replace("::", ".");
        Self {
            terms: (text.replace('.', separator).split_whitespace())
                .map(Term::new)
                .collect(),
            separator,
        }
    }
    /// Most names fail here, before anything is copied.
    fn possible(&self, name: &str, owner: Option<&str>) -> bool {
        let before = owner.map_or(["", ""], |owner| [owner, self.separator]);
        (self.terms.iter()).all(|term| term.exclude || term.within([before[0], before[1], name]))
    }
    /// The name as a list shows it, and where the name itself starts.
    fn whole(&self, name: &str, owner: Option<&str>, text: &mut Vec<char>) -> usize {
        text.clear();
        if let Some(owner) = owner {
            text.extend(owner.chars().chain(self.separator.chars()));
        }
        let base = text.len();
        text.extend(name.chars());
        base
    }
    /// Whether the name is just what was typed, with what it is inside of or without.
    fn exact(&self, text: &[char], base: usize) -> bool {
        let [term] = &self.terms[..] else {
            return false;
        };
        !term.exclude
            && [&text[base..], text].into_iter().any(|text| {
                text.len() == term.word.len()
                    && (text.iter().zip(&term.word)).all(|(&c, &wanted)| term.is(c, wanted))
            })
    }
}

/// What was typed, as it is in each language.
struct Queries {
    colons: Query,
    dots: Query,
}

impl Queries {
    fn new(text: &str) -> Self {
        Self {
            colons: Query::new(text, "::"),
            dots: Query::new(text, "."),
        }
    }
    fn of(&self, file: &File) -> &Query {
        match file.symbols.grammar {
            Grammar::Rust | Grammar::Cpp | Grammar::Php => &self.colons,
            _ => &self.dots,
        }
    }
}

struct Row<'a> {
    exact: bool,
    rank: i32,
    file: &'a File,
    name: &'a str,
    d: &'a Definition,
}

impl Row<'_> {
    fn span(&self) -> Span {
        self.file.symbols.names[self.d.pos as usize].span
    }
    /// What was typed first, then the best, then the short ones, then in a fixed order.
    fn order(&self, other: &Self) -> Ordering {
        let key = |r: &Self| {
            let owner = owner(&r.file.symbols, r.d).map_or(0, str::len);
            (
                Reverse((r.exact, r.rank)),
                r.d.symbol == Symbol::Declaration,
                r.name.len() + owner,
            )
        };
        (key(self).cmp(&key(other)))
            .then_with(|| self.file.path.cmp(&other.file.path))
            .then_with(|| self.d.pos.cmp(&other.d.pos))
    }
}

impl Index {
    /// The declarations that match, the best first, and how many there are. Without a
    /// query it is all of them, in the order of each file.
    pub fn find(&self, query: &str, path: Option<&str>, most: usize) -> (Vec<Found<'_>>, usize) {
        self.find_without(None, query, path, most)
    }

    /// Those of a base that the changed files of `head` no longer have. One that moved
    /// to another file is still there.
    pub fn find_removed(
        &self,
        head: &Index,
        query: &str,
        path: Option<&str>,
        most: usize,
    ) -> (Vec<Found<'_>>, usize) {
        self.find_without(Some(head), query, path, most)
    }

    /// Whether the parser reads the names in this kind of file. A limit can still have
    /// left this one out.
    pub fn reads(&self, path: &str) -> bool {
        let read = |&id: &usize| self.files[id].symbols.grammar.navigable();
        self.paths.get(path).is_some_and(read) || self.left_out.contains_key(path)
    }

    /// How many source files have no names here, because of a limit.
    pub fn unread_count(&self) -> usize {
        self.left_out.len()
    }

    fn find_without(
        &self,
        head: Option<&Index>,
        query: &str,
        path: Option<&str>,
        most: usize,
    ) -> (Vec<Found<'_>>, usize) {
        let query = Queries::new(query);
        let still: HashSet<_> = (head.iter())
            .flat_map(|head| head.files.iter().filter(|file| file.changed))
            .flat_map(|file| listed(file, query.of(file)).map(|(name, d)| key(file, name, d)))
            .collect();
        let still = head.map(|_| &still);
        let files = match path {
            Some(path) => match self.paths.get(path) {
                Some(&id) => &self.files[id..=id],
                None => &[],
            },
            None => &self.files[..],
        };
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 4));
        let each = files.len().div_ceil(threads).max(512);
        let mut parts: Vec<_> = std::thread::scope(|scope| {
            let work = |files| {
                let query = &query;
                move || matching(files, still, query, most)
            };
            let mut chunks = files.chunks(each);
            let first = chunks.next();
            let others: Vec<_> = chunks.map(|files| scope.spawn(work(files))).collect();
            let mut parts: Vec<_> = first.map(|files| work(files)()).into_iter().collect();
            parts.extend(others.into_iter().map(|t| t.join().expect("search")));
            parts
        });
        let total = parts.iter().map(|(_, n)| n).sum();
        let mut rows: Vec<_> = parts
            .iter_mut()
            .flat_map(|(rows, _)| rows.drain(..))
            .collect();
        rows.sort_unstable_by(Row::order);
        rows.truncate(most);
        let found = rows.iter().map(|row| found(row, &query, head.is_some()));
        (found.collect(), total)
    }
}

/// The names of a file that can match.
fn listed<'a>(file: &'a File, query: &Query) -> impl Iterator<Item = (&'a str, &'a Definition)> {
    let all = file.symbols.definitions.iter();
    let classes = file.symbols.cpp.exported.iter();
    all.flat_map(|(name, defs)| defs.iter().map(move |d| (&**name, d)))
        .chain(classes.filter_map(|class| Some((&*class.name, class.own.as_ref()?))))
        .filter(|(name, d)| {
            d.symbol != Symbol::Unlisted
                && query.possible(name, owner(&file.symbols, d))
                && !(file.cppm && file.symbols.directive(d))
        })
}

/// What makes a name of the base the same in the head, also in another file.
fn key<'a>(
    file: &'a File,
    name: &'a str,
    d: &'a Definition,
) -> (Grammar, &'a str, Option<&'a str>) {
    let family = resolve::family(file.symbols.grammar);
    (family, name, owner(&file.symbols, d))
}

fn matching<'a>(
    files: &'a [File],
    still: Option<&HashSet<(Grammar, &str, Option<&str>)>>,
    query: &Queries,
    most: usize,
) -> (Vec<Row<'a>>, usize) {
    let (mut rows, mut total): (Vec<Row>, _) = (vec![], 0);
    let (mut text, mut hits) = (vec![], vec![]);
    for file in files.iter().filter(|f| still.is_none() || f.changed) {
        let query = query.of(file);
        for (name, d) in listed(file, query) {
            if still.is_some_and(|still| still.contains(&key(file, name, d))) {
                continue;
            }
            let (mut exact, mut rank) = (false, i32::from(file.changed));
            if query.terms.is_empty() {
                rank = -(d.pos.min(i32::MAX as u32) as i32);
            } else {
                let base = query.whole(name, owner(&file.symbols, d), &mut text);
                exact = query.exact(&text, base);
                let worth = query.terms.iter().map(|term| {
                    let hit = best(&text, base, term, &mut hits);
                    match term.exclude {
                        true => hit.is_none().then_some(0),
                        false => Some(hit?.score),
                    }
                });
                let Some(worth) = worth.sum::<Option<i32>>() else {
                    continue;
                };
                rank += worth;
            }
            total += 1;
            rows.push(Row {
                exact,
                rank,
                file,
                name,
                d,
            });
            if rows.len() >= 4 * most.max(1) {
                rows.select_nth_unstable_by(most, Row::order);
                rows.truncate(most);
            }
        }
    }
    (rows, total)
}

fn found<'a>(row: &Row<'a>, query: &Queries, removed: bool) -> Found<'a> {
    let query = query.of(row.file);
    let (mut text, mut hits) = (vec![], vec![]);
    let base = query.whole(row.name, owner(&row.file.symbols, row.d), &mut text);
    let mut marks = vec![];
    for term in &query.terms {
        let mut hit = best(&text, base, term, &mut hits);
        while let Some(h) = hit {
            marks.push(h.at as u32);
            hit = hits.get(h.prev as usize).copied();
        }
    }
    marks.sort_unstable();
    marks.dedup();
    Found {
        name: text.into_iter().collect(),
        marks,
        kind: row.d.symbol.word(),
        path: &row.file.path,
        span: row.span(),
        removed,
    }
}
