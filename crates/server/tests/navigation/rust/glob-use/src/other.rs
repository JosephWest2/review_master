// entry: rust.imp.glob-use
// Standard derives add no items.
#[derive(Clone, Debug)]
pub struct Ticket;
//         ^ def other-ticket
// Not visible to the modules that glob this one.
#[allow(dead_code)]
fn price() {}
// ^ def other-price
pub fn refund() {}

#[allow(dead_code)]
pub(self) fn ledger() {}
