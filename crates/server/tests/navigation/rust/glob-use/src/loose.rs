// entry: rust.imp.glob-use
//
// A nested group is not read, so this module may supply `price`, but not
// `Ticket`, which `as _` does not bind.
#[allow(unused_imports)]
pub use crate::{ledger::{balance as price}, other::{refund, Ticket as _}};
