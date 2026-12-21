// entry: rust.imp.glob-use
//
// A name imported by name or declared here shadows the glob.
use crate::model::*;
use crate::other::Ticket;

fn price() {}
// ^ def local-price

fn sell(_: Ticket) {
//         ^ jump other-ticket
    price();
//  ^ jump local-price
}
