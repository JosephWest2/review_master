// entry: rust.imp.glob-use
//
// A child module's glob of its parent also brings in private items.
use super::*;

fn check(_: Hidden) {}
//          ^ jump hidden
