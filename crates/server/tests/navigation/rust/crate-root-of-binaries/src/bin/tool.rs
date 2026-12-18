// entry: rust.imp.crate-root-of-binaries
//
// src/bin/tool.rs is the root of its own crate, so `mod util;` here is
// src/bin/util.rs and `crate::util` means that module, not src/util.rs.
mod util;
use crate::util::helper;

fn main() {
    helper();
//  ^ jump bin-helper; known failure: gets jump lib-helper
}
