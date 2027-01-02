// entry: rust.imp.glob-use
//
// `pub(super)` reaches the parent and everything in it.
use super::rows::*;

fn cell() -> Outcome {
//           ^ jump outcome
    Ok(())
}
