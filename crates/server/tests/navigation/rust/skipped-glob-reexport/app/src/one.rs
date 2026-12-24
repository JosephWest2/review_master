// entry: rust.imp.glob-use
use dep::*;
pub fn sell() { price(); }
//              ^ jump price; marked without dep/src/extra.rs
