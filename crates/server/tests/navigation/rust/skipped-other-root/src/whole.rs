// entry: rust.imp.glob-use
//
// `crate::` is either root, too.
use crate::*;
fn b() { top(); }
//       ^ list top; marked without src/lib.rs
