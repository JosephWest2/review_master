//! Writes the answer for every name in a tree, one line per name, so that two
//! builds can be compared with `diff`. See `tests/navigation/README.md`.
//! Usage: navigation-answers <directory> [output file]
use rvw_git::{DirectoryStore, Reader};
use rvw_intelligence::navigation::{Answer, Candidates, Index, Location};
use rvw_server::navigation::Blobs;
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
    sync::{Arc, RwLock},
    time::Instant,
};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(root), out) = (args.next(), args.next()) else {
        anyhow::bail!("usage: navigation-answers <directory> [output file]");
    };
    let objects = tempfile::tempdir()?;
    let reader = Reader::new(&root, Arc::new(DirectoryStore::new(objects.path())?))?;
    let start = Instant::now();
    let snapshot = reader.snapshot("WORKTREE")?;
    let index = RwLock::new(Index::default());
    let stats = blobs().build(&reader, &snapshot, &Default::default(), &index, || false)?;
    let index = index.into_inner().unwrap();
    let built = start.elapsed();
    let mut w: Box<dyn Write> = match out {
        Some(path) => Box::new(BufWriter::new(fs::File::create(path)?)),
        None => Box::new(BufWriter::new(std::io::stdout().lock())),
    };
    // Anything that makes the answers incomplete goes first, so that diff shows it.
    let mut skipped = stats.skipped_paths.clone();
    skipped.sort();
    let complete = !index.incomplete && !stats.limited && stats.skipped == 0;
    writeln!(
        w,
        "# incomplete {}, limited {}, omitted {}, skipped {}",
        index.incomplete,
        stats.limited,
        snapshot.omitted_count(),
        stats.skipped
    )?;
    for (path, limit) in &skipped {
        writeln!(w, "# skipped {path}: {limit}")?;
    }
    let start = Instant::now();
    let mut names = 0;
    // Paths are relative to the root and sorted, and names come in source order.
    for path in snapshot.files().keys() {
        let lines = fs::read(Path::new(&root).join(path)).unwrap_or_default();
        let lines = lines.split(|&b| b == b'\n').collect::<Vec<_>>();
        // Names of a page share lists, so its answers are compared too.
        let mut lists = Candidates::default();
        let links = (index.identifiers(path, 0))
            .map(|id| id.preload(&mut lists))
            .collect::<Vec<_>>();
        for link in &links {
            let span = link.span;
            let [first, last] = span.columns;
            let name = lines
                .get(span.line as usize - 1)
                .and_then(|l| l.get(first as usize - 1..last as usize))
                .map(String::from_utf8_lossy)
                .unwrap_or_default();
            let answer = describe(&index.lookup(path, span.line, first));
            write!(w, "{path}:{}:{first}\t{name}\t{answer}", span.line)?;
            let paged = describe(match link.answer {
                Answer::Candidates { id } => &lists.answers()[id],
                ref answer => answer,
            });
            if paged != answer {
                write!(w, "\tin a page {paged}")?;
            }
            if link.incomplete {
                write!(w, "\tincomplete")?;
            }
            writeln!(w)?;
            names += 1;
        }
    }
    w.flush()?;
    eprintln!(
        "{} files, {} indexed, {names} names; index {built:?}, answers {:?}; skipped {}, limited {}",
        snapshot.files().len(),
        index.file_count(),
        start.elapsed(),
        stats.skipped,
        stats.limited,
    );
    for (path, limit) in &skipped {
        eprintln!("skipped {path}: {limit}");
    }
    if !complete {
        eprintln!(
            "the answers are incomplete (incomplete {}, limited {}, omitted {}, skipped {})",
            index.incomplete,
            stats.limited,
            snapshot.omitted_count(),
            stats.skipped
        );
        std::process::exit(2);
    }
    Ok(())
}

// The output must not depend on how busy the machine is.
fn blobs() -> Blobs {
    Blobs::without_time_limit()
}

fn at(l: &Location) -> String {
    format!("{}:{}:{}", l.path, l.span.line, l.span.columns[0])
}

fn describe(answer: &Answer) -> String {
    match answer {
        Answer::Jump { badge, target } => format!("jump {badge:?} {}", at(target)),
        Answer::Matches {
            badge,
            targets,
            truncated,
        } => {
            // In the order the reader sees them: the order is part of the answer.
            let targets = targets.iter().map(at).collect::<Vec<_>>();
            let more = if *truncated { " and more" } else { "" };
            format!("list {badge:?} {}{more}", targets.join(" "))
        }
        Answer::Outside {
            path,
            line,
            statement,
            reference,
        } => {
            let place = match (path, line) {
                (Some(p), Some(l)) => format!("{p}:{l}"),
                (Some(p), None) => p.to_string(),
                _ => "-".to_owned(),
            };
            let statement = statement.split_whitespace().collect::<Vec<_>>().join(" ");
            format!("outside {place} {} {statement}", reference.unwrap_or("-"))
        }
        // The parser alone never answers these: they come from an attached
        // index and from paged candidate lists.
        Answer::External { origin, .. } => format!("external {origin}"),
        Answer::Candidates { id } => format!("candidates {id}"),
        Answer::NameOnly => "name only".to_owned(),
        Answer::None => "nothing".to_owned(),
    }
}
