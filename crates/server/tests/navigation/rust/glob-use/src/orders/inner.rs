// entry: rust.imp.glob-use
//
// From inside `orders`, its private items are visible, but still not an
// enum's variant, a local, nor a function's own `use`.
use super::{credit, total, Mark, Order};
//          ^ jump credit
//                  ^ jump total
//                         ^ jump mark
//                               ^ jump order

fn pay() -> u8 {
    credit();
//  ^ jump credit
    total();
//  ^ jump total
    let _ = Mark;
//          ^ jump mark
    Order::first()
//  ^ jump order
}
