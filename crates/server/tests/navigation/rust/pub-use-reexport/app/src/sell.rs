// entry: rust.imp.pub-use-reexport
//
// Within the crate, through the root's `pub use`.
use crate::Ticket;

fn sell(_: Ticket) {}
//         ^ jump ticket
