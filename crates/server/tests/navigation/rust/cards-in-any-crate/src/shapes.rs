// entry: rust.card.shadowing-trait-imports-and-spellings
use other::Ticket as str;

pub trait Shape {}

pub fn letters(text: &str) -> usize {
    //                ^ nothing
    text.chars().count()
    //   ^ nothing
    //           ^ nothing
}
