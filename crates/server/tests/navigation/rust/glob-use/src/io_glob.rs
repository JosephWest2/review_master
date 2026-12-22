// entry: rust.imp.glob-use
//
// A glob that is not read still leaves a primitive type its card.
use std::io::*;

pub fn read() -> Result<u32> {
//                      ^ outside
    Ok(1)
}
