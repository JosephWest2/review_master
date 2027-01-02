// entry: rust.imp.crate-root-of-binaries
//
// src/main.rs beside src/lib.rs is its own crate, but its modules are in
// src/ as the library's are.
mod app;
use crate::app::start;

fn main() {
    start();
//  ^ jump app-start
}
