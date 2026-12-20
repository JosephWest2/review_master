// entry: rust.def.associated-type-binding-across-files
//
// This module declares its own `Base`, but `super::Base` and `crate::Base`
// name the one lib.rs imports.
pub trait Base {
    type Item;
}

pub fn up(_: impl super::Base<Item = u8>) {}
//                            ^ jump trait-item; known failure: gets list struct
pub fn root(_: impl crate::Base<Item = u8>) {}
//                              ^ jump trait-item; known failure: gets list struct
