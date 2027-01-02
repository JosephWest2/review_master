// entry: rust.imp.glob-use
use crate::dups::*;
use crate::model::*;
use crate::nest::*;

fn books(_: Ticket) {
//          ^ jump model-ticket
    balance();
//  ^ jump dup-balance
    price();
//  ^ jump price
    nest();
}
