// entry: rust.imp.pub-use-reexport
//
// The crate root supplies its own `#[macro_export]` macros, not another crate's.
use crate::mac;

fn run() {
    mac!();
//  ^ jump app-mac or list app-mac
}

// Both crates export a `shout!`; the crate root supplies its own.
use crate::shout;
//         ^ jump app-shout; known failure: gets list app-shout, dep-shout

fn call() {
    shout!();
//  ^ jump app-shout
}
