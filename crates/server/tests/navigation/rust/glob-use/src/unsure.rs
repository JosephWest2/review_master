// entry: rust.imp.glob-use
//
// The same through a `pub use` of `price`.
use crate::relay::price;

fn sell() {
    price();
//  ^ list price
}
