// entry: rust.imp.workspace-path-dependencies
//
// `shapes` re-exports the attribute `instrument` (#315) beside its module.
use shapes::{instrument, Circle};
//           ^ list shapes-instrument, tools-instrument
// The first `tint` is the module.
use shapes::{tint::tint, Square};
//           ^ list tint-module

#[instrument]
//^ list shapes-instrument, tools-instrument
fn traced(_: Circle, _: Square) {}
