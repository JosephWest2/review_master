// entry: rust.imp.pub-use-reexport
macro_rules! mac {
//           ^ def app-mac
    () => {};
}

mod model;
mod sell;
mod uses;
mod derives;
mod vis;
mod textual;
mod rootmac;

pub use model::Ticket;
