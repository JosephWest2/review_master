// entry: rust.imp.glob-use
#[cfg(test)]
mod tests;

pub struct Ticket;
//         ^ def model-ticket
pub fn price() {}
//     ^ def price
struct Hidden;
//     ^ def hidden

// The usual way to share a `macro_rules!` within the crate.
macro_rules! audit {
//           ^ def audit
    () => {};
}
pub(crate) use audit;

// Modules and an alias named like an attribute, a binding and a parameter.
pub fn inline() {}
//     ^ def inline-fn
pub fn convert<T>() {}
//     ^ def convert
pub mod test {}
//      ^ def test-mod
pub mod time {}
//      ^ def time-mod
pub type Result<T> = core::result::Result<T, ()>;
//              ^ def alias-t
