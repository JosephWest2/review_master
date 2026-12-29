// entry: rust.imp.glob-use
//
// Items and imports inside an inline module or a function are not this
// module's.
pub fn nest() {}
#[allow(dead_code)]
mod inner {
    pub fn balance() {}
    pub use crate::other::refund as price;
}
#[allow(dead_code, unused_imports)]
fn local() {
    use crate::other::Ticket;
}
