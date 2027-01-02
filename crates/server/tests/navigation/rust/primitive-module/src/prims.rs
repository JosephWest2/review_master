// entry: rust.imp.glob-use
//
// A module named `str` is not the type `str`, as with `use core::str`.
use crate::core_like::str;

pub fn lossy(s: &str) -> std::borrow::Cow<'_, str> {
//                                            ^ outside; known failure: gets list text-str
    std::borrow::Cow::Borrowed(s)
}
