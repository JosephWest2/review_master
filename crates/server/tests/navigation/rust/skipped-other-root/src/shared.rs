// entry: rust.imp.glob-use
//
// The library and the binary both declare this module. Without one of the two
// files the other looks like the only parent.
use super::*;
fn a() { top(); }
//       ^ list top; marked without src/lib.rs
