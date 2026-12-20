// entry: rust.imp.crate-root-of-binaries
pub mod parser;
pub mod util;

// Control: in the library, crate:: is src/.
use crate::util::helper;
pub fn run() {
    helper();
//  ^ jump lib-helper
}
