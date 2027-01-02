// entry: rust.imp.glob-use
//
// `made` may declare `price` through its macro, so only it can be ruled
// out by what is visible, not `price` itself.
use crate::made::*;
use crate::model::*;

fn sell() {
    price();
//  ^ list price
    made();
//  ^ jump made
}
