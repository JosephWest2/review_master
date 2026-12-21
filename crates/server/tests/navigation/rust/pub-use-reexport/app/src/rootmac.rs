// entry: rust.imp.pub-use-reexport
//
// The crate root supplies its own `#[macro_export]` macros, not another crate's.
use crate::mac;

fn run() {
    mac!();
//  ^ jump app-mac or list app-mac
}
