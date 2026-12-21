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
