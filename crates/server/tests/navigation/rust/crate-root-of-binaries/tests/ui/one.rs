// entry: rust.imp.crate-root-of-binaries
//
// A test directory with no main.rs can hold crates of its own, as trybuild's
// do, or modules of the tests beside it: both readings are offered.
mod helpers;
use crate::helpers::m;

fn main() {
    m();
//  ^ list ui-m, tests-m
}
