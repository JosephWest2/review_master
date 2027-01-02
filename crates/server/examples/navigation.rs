//! Cold snapshot build, all links of a file as the app sends them, and individual warm lookups.
//! Name a file several times to see warm passes.
//! Pass a repository root, a JSON array of {path,line,column}, then optional file paths.
use rvw_git::{DirectoryStore, Reader};
use rvw_intelligence::navigation::{Candidates, Index};
use rvw_server::navigation::Blobs;
use serde_json::{Value, json};
use std::{
    sync::{Arc, RwLock},
    time::Instant,
};
fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let root = args.next().unwrap();
    let queries: Vec<Value> = serde_json::from_reader(std::fs::File::open(args.next().unwrap())?)?;
    let temp = tempfile::tempdir()?;
    let reader = Reader::new(root, Arc::new(DirectoryStore::new(temp.path())?))?;
    let start = Instant::now();
    let snapshot = reader.snapshot("HEAD")?;
    let manifest = start.elapsed();
    let index = RwLock::new(Index::default());
    let stats =
        Blobs::default().build(&reader, &snapshot, &Default::default(), &index, || false)?;
    let elapsed = start.elapsed();
    let index = index.into_inner().unwrap();
    eprintln!(
        "{stats:?} tree {} files {} indexed {} incomplete {} manifest {:?} cold total {:?}",
        snapshot.tree(),
        snapshot.files().len(),
        index.file_count(),
        index.incomplete,
        manifest,
        elapsed
    );
    for path in args {
        // As the app fills its pages, with the list of candidates of each name.
        let start = Instant::now();
        let mut lists = Candidates::default();
        let links = (index.identifiers(&path, 0))
            .map(|id| id.preload(&mut lists))
            .collect::<Vec<_>>();
        let compute = start.elapsed();
        let bytes = serde_json::to_vec(&(&links, lists.answers()))?.len();
        eprintln!(
            "{path} identifiers {} lists {} compute {:?} with JSON {:?} bytes {bytes}",
            links.len(),
            lists.answers().len(),
            compute,
            start.elapsed()
        );
    }
    let answers = queries
        .into_iter()
        .map(|mut q| {
            let path = q["path"].as_str().unwrap();
            let line = q["line"].as_u64().unwrap() as u32;
            let column = q["column"].as_u64().unwrap() as u32;
            let start = Instant::now();
            let answer = index.lookup(path, line, column);
            let us = start.elapsed().as_secs_f64() * 1e6;
            q["answer"] = json!(answer);
            q["elapsed_us"] = json!(us);
            q
        })
        .collect::<Vec<_>>();
    println!("{}", serde_json::to_string(&answers)?);
    Ok(())
}
