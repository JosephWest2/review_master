// entry: rust.imp.crate-root-of-binaries
mod support;
use crate::support::helper;

fn main() {
    helper();
//  ^ jump bench-helper
}
