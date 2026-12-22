// entry: rust.imp.glob-use
//
// A function's own import shadows the module's item of the same name.
pub struct Ticket;

pub fn copy() {
    use crate::model::Ticket;
    let _ = Ticket;
//          ^ jump model-ticket
}
