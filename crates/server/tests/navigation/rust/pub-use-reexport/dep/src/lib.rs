// entry: rust.imp.pub-use-reexport
mod inner;
mod shop;
mod other;
pub mod traced;
pub mod gadget;
pub mod component;
mod error;
pub use error::*;
mod defaults;
mod assets;
pub use defaults::default;
#[macro_export]
macro_rules! mac {
//           ^ def dep-mac
    () => {};
}

#[macro_export]
macro_rules! shout {
//           ^ def dep-shout
    () => {};
}

pub use inner::Thing;
pub use shop::*;
pub use attrs::*;

// A braced struct is only a type, so a function can share its name.
pub struct Maker {
//         ^ def maker-struct
    pub x: u8,
}
pub use other::Maker;
