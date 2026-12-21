// entry: rust.imp.glob-use
//
// `alias` supplies the module `ledger`, which a name before `::` is not looked
// up in, so this stays the list.
use crate::alias::ledger;

fn books() {
    ledger::balance();
//  ^ list ledger, ledger-module
}
