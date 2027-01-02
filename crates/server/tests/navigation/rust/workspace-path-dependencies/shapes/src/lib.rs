// entry: rust.imp.workspace-path-dependencies
pub mod area;
mod outline;

pub use outline::outline;

pub struct Circle;
//         ^ def circle

pub struct Square;
//         ^ def shapes-square
mod macros;

pub trait Shape {}

pub struct Node;
//         ^ def shapes-node

pub fn draw() {}
//     ^ def draw-fn

mod paint;
pub use paint::fill;

pub mod str {}
//      ^ def shapes-str-module

// A module beside an attribute of the same name from another crate.
pub mod instrument {}
//      ^ def shapes-instrument
pub use tools::instrument;

pub mod tint;
//      ^ def tint-module

// A `#[macro_export]` macro renamed within its own crate.
#[macro_export]
macro_rules! _impl_shape {
//           ^ def impl-shape
    () => {};
}
pub use crate::_impl_shape as impl_shape;
//                            ^ jump impl-shape
