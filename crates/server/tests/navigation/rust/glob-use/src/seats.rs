// entry: rust.imp.glob-use
//
// The glob in a nested group is not read, but cannot shadow a value that
// this module declares: a tuple struct is a value too.
#[allow(unused_imports)]
use crate::{made::*, other::{refund}};

pub struct Seat(pub u8);
//         ^ def seat
