// entry: rust.imp.glob-use
//
// `loose` may supply `price` too.
use crate::loose::*;
use crate::model::*;

fn sell() {
    price();
//  ^ list price
}

fn keep(_: Ticket) {}
//         ^ jump model-ticket
