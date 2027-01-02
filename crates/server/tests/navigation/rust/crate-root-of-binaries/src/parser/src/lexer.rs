// entry: rust.imp.crate-root-of-binaries
use crate::app::start;
use crate::util::helper;

pub fn lex() {
    helper();
//  ^ jump lib-helper
    start();
//  ^ jump app-start
}
