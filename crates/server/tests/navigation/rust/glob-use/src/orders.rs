// entry: rust.imp.glob-use
//
// What this module supplies is its module-level items and imports: not an
// enum's variant, a local, nor a function's own `use`.
pub struct Order {
//         ^ def order
    pub id: u8,
}

impl Order {
    pub fn first() -> u8 {
        0
    }
}

pub struct Mark;
//         ^ def mark

pub enum Line {
    Order(u8),
}

pub fn credit() {}
//     ^ def credit
pub fn total() {}
//     ^ def total

#[allow(dead_code)]
fn tally() {
    use crate::other::refund as credit;
    credit();
    let total = 1;
    let _ = total;
}

mod inner;
