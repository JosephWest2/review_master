use std::{fs, path::Path, time::SystemTime};

fn main() {
    let client = Path::new("../../client");
    // Watch the whole output, including added and removed assets.
    println!("cargo::rerun-if-changed=../../client/dist");
    let built = fs::metadata(client.join("dist/index.html"))
        .and_then(|file| file.modified())
        .expect("missing web client: run `make client` at the workspace root before Cargo");

    // Catch direct Cargo builds that bypass the Makefile.
    for entry in client.read_dir().unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy();
        if matches!(
            name.as_ref(),
            "src" | "public" | "index.html" | "package.json" | "package-lock.json"
        ) || name.contains("config.")
            || name.starts_with(".env")
        {
            println!("cargo::rerun-if-changed={}", path.display());
            assert!(
                !newer_than(&path, built),
                "stale web client: run `make client` at the workspace root before Cargo"
            );
        }
    }
}

fn newer_than(path: &Path, built: SystemTime) -> bool {
    path.metadata().unwrap().modified().unwrap() > built
        || (path.is_dir()
            && path
                .read_dir()
                .unwrap()
                .any(|entry| newer_than(&entry.unwrap().path(), built)))
}
