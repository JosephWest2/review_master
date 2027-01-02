// entry: rust.imp.glob-use
//
// Two globs supply `Ticket`, which is an error only where it is used. Only
// one supplies `price`.
use crate::model::*;
use crate::other::*;

fn sell(_: Ticket) {
//         ^ list model-ticket, other-ticket
    price();
//  ^ jump price
}
