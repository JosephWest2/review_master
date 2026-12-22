// entry: rust.imp.glob-use
//
// Like `core`: a module `str`, a macro call that may declare more, and a glob.
pub mod str {}
//      ^ def text-str

noop!();

#[allow(unused_imports)]
pub use crate::extra::*;
