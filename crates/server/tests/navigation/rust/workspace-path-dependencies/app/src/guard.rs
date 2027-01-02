// entry: rust.imp.workspace-path-dependencies
//
// Inside a `use` line, the original name of `Square as LocalSquare` is
// crate::local's Square. The other statement's `Square` comes from another
// crate and does not answer for it.
use shapes::Square;
use crate::local::{Square as LocalSquare};
//                 ^ jump local-square; known failure: gets list local-square, shapes-square

// Control: outside the `use` lines each name answers from its own import.
pub fn shapes() -> (Square, LocalSquare) {
//                  ^ jump shapes-square
//                          ^ jump local-square
    todo!()
}
