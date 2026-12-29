// entry: rust.imp.glob-use
//
// `ledger` in `other` is `pub(self)`, so `other` does not supply it here.
use crate::ledger::*;
use crate::other::*;

fn books() {
    ledger();
//  ^ jump ledger
    refund();
}
