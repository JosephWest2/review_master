// entry: rust.imp.glob-use
//
// `sales.rs` has the same text in both crates, and so the same parse.
use crate::model::*;
fn check(_: Ticket) { price(); }
//          ^ jump two-ticket
//                    ^ jump two-price
