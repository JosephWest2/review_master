// entry: rust.imp.glob-use
//
// `cover` supplies its own `Ticket`, not the one of its glob.
use crate::cover::*;

fn sell(_: Ticket) {}
//         ^ jump other-ticket
