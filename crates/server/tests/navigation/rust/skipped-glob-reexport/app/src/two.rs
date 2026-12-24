// entry: rust.imp.pub-use-reexport
use dep::Ticket;
use dep::price;
pub fn sell(_: Ticket) { price(); }
//             ^ jump ticket; marked without dep/src/stock.rs
//                       ^ jump price; marked without dep/src/front.rs
