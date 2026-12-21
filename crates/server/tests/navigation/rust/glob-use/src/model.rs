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
