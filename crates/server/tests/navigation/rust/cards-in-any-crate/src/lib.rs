// entry: rust.card.standard-library-assumed
//
// None of this keeps the cards away: `no_std`, a dependency named `core`, an
// `include!` that is missing, and a trait from elsewhere.
#![no_std]
include!("generated.rs");
use crate::shapes::Shape as _;

mod shapes;

pub fn letters(text: &str) -> u32 {
    //                          ^ outside
    text.chars().count() as u32
    //   ^ outside
    //           ^ outside
}
