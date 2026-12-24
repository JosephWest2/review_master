// entry: rust.imp.pub-use-reexport
//
// `dep` re-exports its private `Result` only within its own crate.
use dep::*;

pub fn f() -> Result<(), Error> {
//            ^ outside; known failure: gets list dep-result
//                       ^ jump dep-error
    Ok(())
}
