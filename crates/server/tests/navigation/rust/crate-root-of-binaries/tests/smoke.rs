// entry: rust.imp.crate-root-of-binaries
//
// tests/common/ has no main.rs, so it belongs to the tests beside it.
mod common;
use crate::common::helper;

#[test]
fn smoke() {
    helper();
//  ^ jump common-helper
}
