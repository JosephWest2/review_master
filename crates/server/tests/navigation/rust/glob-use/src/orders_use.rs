// entry: rust.imp.glob-use
//
// Through two globs, one of them over a module with an inline module.
use crate::relay3::{credit, total, Mark, Order};
//                  ^ jump credit
//                          ^ jump total
//                                       ^ jump order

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
