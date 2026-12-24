// entry: rust.imp.glob-use
//
// `quiet` supplies no `Ticket`.
use crate::model::*;
use crate::quiet::*;

fn sell(_: Ticket) {
//         ^ jump model-ticket
    quiet();
}
