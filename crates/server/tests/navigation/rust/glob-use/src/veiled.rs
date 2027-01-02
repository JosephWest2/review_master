// entry: rust.imp.glob-use
//
// `veil` may supply its own `Ticket` rather than the one of its glob.
use crate::veil::*;

fn sell(_: Ticket) {}
//         ^ list model-ticket, other-ticket
