//! Writes the answer for every name in a tree, one line per name, so that two
//! builds can be compared with `diff`. See `tests/navigation/README.md`.
//! Usage: navigation-answers <directory> [output file]
use rvw_git::{DirectoryStore, Reader};
use rvw_intelligence::navigation::{Answer, Index, Location};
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
    let stats =
        Blobs::default().build(&reader, &snapshot, &Default::default(), &index, || false)?;
    let index = index.into_inner().unwrap();
    let built = start.elapsed();
    let mut w: Box<dyn Write> = match out {
        Some(path) => Box::new(BufWriter::new(fs::File::create(path)?)),
        None => Box::new(BufWriter::new(std::io::stdout().lock())),
    };
    let start = Instant::now();
    let mut names = 0;
    // Paths are relative to the root and sorted, and names come in source order.
    for path in snapshot.files().keys() {
        let lines = fs::read(Path::new(&root).join(path)).unwrap_or_default();
        let lines = lines.split(|&b| b == b'\n').collect::<Vec<_>>();
        for link in index.links(path) {
            let span = link.span;
            let [first, last] = span.columns;
            let name = lines
                .get(span.line as usize - 1)
                .and_then(|l| l.get(first as usize - 1..last as usize))
                .map(String::from_utf8_lossy)
                .unwrap_or_default();
            let answer = index.lookup(path, span.line, first);
            writeln!(
                w,
                "{path}:{}:{first}\t{name}\t{}",
                span.line,
                describe(&answer)
            )?;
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
    Ok(())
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
            // A list's order is not part of the answer.
            let mut targets = targets.iter().map(at).collect::<Vec<_>>();
            targets.sort();
            let more = if *truncated { " and more" } else { "" };
            format!("list {badge:?} {}{more}", targets.join(" "))
        }
        Answer::Outside {
            path,
            line,
            statement,
            ..
        } => {
            let place = match (path, line) {
                (Some(p), Some(l)) => format!("{p}:{l}"),
                (Some(p), None) => p.to_string(),
                _ => "-".to_owned(),
            };
            let statement = statement.split_whitespace().collect::<Vec<_>>().join(" ");
            format!("outside {place} {statement}")
        }
        Answer::NameOnly => "name only".to_owned(),
        Answer::None => "nothing".to_owned(),
    }
}
