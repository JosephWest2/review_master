// entry: rust.imp.pub-use-reexport
macro_rules! mac {
//           ^ def app-mac
    () => {};
}

#[macro_export]
macro_rules! shout {
//           ^ def app-shout
    () => {};
}

mod model;
mod sell;
mod uses;
mod derives;
mod vis;
mod textual;
mod rootmac;
mod globbed;

pub use model::Ticket;
