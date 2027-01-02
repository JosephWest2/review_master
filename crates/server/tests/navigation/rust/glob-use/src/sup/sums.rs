// entry: rust.imp.glob-use
//
// The parent globs this file too, but not its private `use`.
use super::Row;

pub fn sum(_: Row) {}
//            ^ jump row
