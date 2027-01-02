// entry: rust.imp.crate-root-of-binaries
//
// A package nested under another package's src/ has its own src/.
mod util;
use crate::util::helper;

pub fn cat() {
    helper();
//  ^ jump nested-helper
}
