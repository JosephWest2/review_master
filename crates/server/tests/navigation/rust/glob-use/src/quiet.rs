// entry: rust.imp.glob-use
//
// A private import is not visible to modules that glob this one.
#[allow(unused_imports)]
use crate::other::Ticket;
pub fn quiet() {}
