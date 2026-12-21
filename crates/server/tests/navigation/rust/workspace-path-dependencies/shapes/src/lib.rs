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
