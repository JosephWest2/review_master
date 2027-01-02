// entry: rust.imp.crate-root-of-binaries
//
// src/bin/ is shared, so crate:: in a module beside flat.rs cannot say that
// flat.rs is its root.
mod flat_util;

pub fn in_root() {}
//     ^ def in-root

fn main() {
    flat_util::call();
}
