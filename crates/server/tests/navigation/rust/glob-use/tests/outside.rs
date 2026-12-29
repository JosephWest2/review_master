// entry: rust.imp.glob-use
//
// An integration test is another crate, so `pub(crate)` does not reach it.
use shop::*;

fn check() -> Sum {
//            ^ list sum-alias
    total();
//  ^ jump total-fn
    0
}
