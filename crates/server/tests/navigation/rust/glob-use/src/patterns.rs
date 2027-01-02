// entry: rust.imp.glob-use
//
// The path of a tuple struct pattern names the struct.
use crate::seats::*;

fn unpack(s: Seat) -> u8 {
    let Seat(n) = s;
//      ^ jump seat
    n
}
