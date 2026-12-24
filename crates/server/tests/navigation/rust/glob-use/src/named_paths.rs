// entry: rust.imp.glob-use
//
// `hub` supplies the function `ledger`, not a module or type.
use crate::hub::ledger;

fn books() {
    ledger::balance();
//  ^ list ledger, ledger-module
}
