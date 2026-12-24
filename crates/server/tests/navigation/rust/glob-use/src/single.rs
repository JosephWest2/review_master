// entry: rust.imp.glob-use
//
// One glob supplies each name.
use crate::model::*;

fn sell(_: Ticket) {
//         ^ jump model-ticket
    price();
//  ^ jump price
}

use crate::model::audit;

fn check() {
    audit!();
//  ^ jump audit
}

use crate::seats::Seat;

fn seat() -> Seat {
    Seat(1)
//  ^ jump seat
}

use crate::hub::{balance, ledger};

fn books() {
    ledger();
//  ^ jump ledger
    balance();
//  ^ jump balance
    // A plain read of a name in no known namespace.
    let _ = Seat;
//          ^ jump seat
}

fn show() {
    // A name in a macro's tokens that is not a use.
    println!("{price}", price = 1);
//                      ^ list price
    // A turbofish in a macro's tokens is a call.
    let _ = vec![convert::<u8>()];
//               ^ jump convert
}

fn admit() {
    // A unit struct is also a value.
    let _ = Ticket;
//          ^ jump model-ticket
}
