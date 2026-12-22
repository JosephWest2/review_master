// entry: rust.imp.glob-use
use crate::stray::*;

fn run() {
    s();
//  ^ jump inline-s; known failure: gets list stray-s
}
