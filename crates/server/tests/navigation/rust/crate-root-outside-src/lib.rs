// entry: rust.imp.crate-root-outside-src
pub mod a;
pub mod c;

// Control: in lib.rs itself, crate::c is c.rs.
use crate::c::f;

pub fn run() {
    f();
//  ^ jump root-f
}
