// entry: rust.imp.crate-root-of-binaries
mod util;
use crate::util::helper;

#[test]
fn works() {
    helper();
//  ^ jump test-helper
}
