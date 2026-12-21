// entry: rust.imp.workspace-path-dependencies
//
// The import brings in both the `#[macro_export]` macro and the function.
use shapes::{draw, Circle};
//           ^ list draw-macro, draw-fn
// The function `fill` is re-exported (#315), so only the macro is found.
use shapes::{fill, Square};
//           ^ list fill-macro, fill-fn

pub fn calls() {
    // A closure in the arguments does not make the macro a call.
    draw!(Circle, [group(|f| { f })]);
//  ^ jump draw-macro
    draw();
//  ^ jump draw-fn
    // Only `fill!` names the macro, also inside another macro's arguments.
    draw!(fill());
//        ^ jump fill-fn; known failure: gets list fill-fn, fill-macro
}
