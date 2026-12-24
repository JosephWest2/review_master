// entry: rust.imp.glob-use
//
// Two modules that glob each other.
use crate::ring_a::*;

fn spin() {
    alpha();
//  ^ jump alpha
    beta();
//  ^ jump beta
}
