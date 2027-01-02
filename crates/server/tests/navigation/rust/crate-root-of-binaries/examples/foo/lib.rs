// entry: rust.imp.crate-root-of-binaries
//
// So can an example directory with no main.rs, such as a custom path.
mod helpers;
use crate::helpers::m;

pub fn run() {
    m();
//  ^ list foo-m, examples-m
}
