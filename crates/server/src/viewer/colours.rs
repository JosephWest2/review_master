//! Colours that arrive after the first paint, for files without a grammar.
use rvw_intelligence::{Styles, fallback};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
};

pub const COLOUR_HELPER: &str = "--colour-helper";

/// The other end of `colour`. It ends itself, so that it does not outlive a
/// daemon that was killed.
pub fn colour_helper() -> bool {
    std::thread::spawn(|| {
        std::thread::sleep(fallback::TIME);
        std::process::exit(1);
    });
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        return false;
    }
    input
        .split_once('\n')
        .and_then(|(definition, source)| fallback::classes(definition, source))
        .is_some_and(|classes| std::io::stdout().write_all(&classes).is_ok())
}

/// Runs in a process of its own, which also takes the engine's memory with it.
pub(super) fn colour(definition: &str, source: &str) -> Option<Styles> {
    let mut child = Command::new(std::env::current_exe().ok()?)
        .arg(COLOUR_HELPER)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // The helper reads everything before it writes. When it ends early, its
    // output is missing too.
    let mut pipe = child.stdin.take()?;
    let _ = pipe.write_all(format!("{definition}\n{source}").as_bytes());
    drop(pipe);
    let output = child.wait_with_output().ok()?;
    fallback::styles(output.stdout, source).filter(|_| output.status.success())
}
