// entry: rust.imp.pub-use-reexport
//
// A `macro_rules!` earlier in the crate's root comes before any import.
use dep::*;

fn run() {
    mac!();
//  ^ jump app-mac or list app-mac
}

fn quiet() {
    // `hidden` is a `macro_rules!` in `dep`, which no path names.
    hidden!();
//  ^ nothing; known failure: gets list hidden-mac
}
