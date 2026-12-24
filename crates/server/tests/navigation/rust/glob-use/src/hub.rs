// entry: rust.imp.glob-use
//
// `ledger` in the nested group below is a path, not a name it binds.
pub use crate::ledger::*;
#[allow(unused_imports)]
use crate::{ledger::{Entry}, other::{refund}};

// A nested group in an inline module binds names only there.
#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use crate::{ledger::{balance}, other::{refund}};
}
