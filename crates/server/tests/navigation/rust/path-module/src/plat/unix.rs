// entry: rust.imp.glob-use
//
// Declared from the crate root, so `super` is the root, not `plat`.
use super::*;

fn run() {
    top_fn();
//  ^ list root-top
}
