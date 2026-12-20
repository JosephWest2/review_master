// entry: rust.def.associated-type-binding-across-files
//
// A trait declared in another file of the repository gives a list of every
// type of the name, though its import says which trait is meant.
mod a;
mod base;
use crate::base::Base;

pub struct Item;
//         ^ def struct

pub fn bound(_: impl Base<Item = Item>) {}
//                        ^ jump trait-item; known failure: gets list struct
