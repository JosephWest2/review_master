// entry: rust.imp.glob-use
//
// A name a nested group imports shadows the glob, though the group is not
// read.
use crate::{ledger::{balance}, other::{refund}};
use crate::dups::*;

fn books() {
    balance();
//  ^ list balance
    refund();
}
