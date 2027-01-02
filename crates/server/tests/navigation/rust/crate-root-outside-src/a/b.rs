// entry: rust.imp.crate-root-outside-src
//
// Cargo.toml sets `[lib] path = "lib.rs"`, so the crate root is lib.rs at
// the top, and `crate::c` is c.rs there, not a/c.rs next to this file.
use crate::c::f;

pub fn g() {
    f();
//  ^ jump root-f; known failure: gets jump nested-f
}
