// entry: rust.imp.crate-root-of-binaries
use crate::shared;
use crate::util::helper;

pub fn run() {
    helper();
//  ^ jump multi-helper
    shared();
//  ^ jump multi-shared
}
