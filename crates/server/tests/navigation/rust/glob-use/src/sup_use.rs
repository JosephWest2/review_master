// entry: rust.imp.glob-use
//
// The parent's glob does not carry a `pub(super)` item further out.
use crate::single::*;
use crate::sup::*;

fn row(_: Row) -> Outcome {}
//        ^ jump row
//                ^ list outcome
