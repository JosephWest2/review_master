// entry: rust.imp.glob-use
//
// A glob in a function is not visible outside it, as with `use Enum::*`.
use crate::model::*;

fn sell(_: Ticket) {}
//         ^ jump model-ticket

#[allow(dead_code)]
fn refunds() {
    use crate::other::*;
    refund();
}
