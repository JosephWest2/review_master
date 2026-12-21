// entry: rust.imp.workspace-path-dependencies
use shapes::area::{compute, scale};
//                          ^ nothing; known failure: gets list private-scale
use shapes::Circle;
// `geometry` is the package `geom-core`, renamed in [workspace.dependencies].
use geometry::rotate;
// The dependency key is `tools-impl`; code names the library, `tools`.
use tools::tidy;
// A re-export (#315). Another crate cannot name the private `mod outline`.
use shapes::{outline, Square as _};
//           ^ jump outline-fn; known failure: gets list outline-fn
// The package's own library, from its binary.
use app::helper;
// Taken from the registry, so not the copy under vendor/.
use serde::Serialize;
// broken/Cargo.toml does not parse, so its crate is not known.
use broken::Thing;

fn main() {
    compute();
//  ^ jump compute
    let _ = Circle;
//          ^ jump circle
    rotate();
//  ^ jump rotate
    tidy();
//  ^ jump tidy
    helper();
//  ^ jump helper
    outline();
//  ^ jump outline-fn; known failure: gets list outline-fn
    let _ = Serialize;
//          ^ list vendored-serialize
    let _ = Thing;
//          ^ list broken-thing
}
