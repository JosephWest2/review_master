// entry: rust.imp.crate-root-of-binaries
//
// A binary in a directory: src/bin/multi/main.rs is the root, and its
// modules sit beside it.
mod cmd;
mod util;

pub fn shared() {}
//     ^ def multi-shared

fn main() {
    cmd::run();
}
