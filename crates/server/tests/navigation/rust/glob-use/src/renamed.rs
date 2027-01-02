// entry: rust.imp.glob-use
//
// A name in a `use` is the name it imports, not one the glob supplies.
use crate::err::*;
#[allow(unused_imports)]
use std::io::{Error as IoError};
//            ^ outside; known failure: gets list err-error
