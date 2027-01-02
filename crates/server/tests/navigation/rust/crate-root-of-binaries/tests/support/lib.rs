// entry: rust.imp.crate-root-of-binaries
//
// A directory under tests/ with its own Cargo.toml is a package.
mod helpers;
use crate::helpers::m;

pub fn run() {
    m();
//  ^ jump support-m
}
