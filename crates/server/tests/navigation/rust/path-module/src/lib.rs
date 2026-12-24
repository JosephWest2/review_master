// entry: rust.imp.glob-use
pub mod plat;
#[path = "plat/unix.rs"]
mod sys;
mod user;
pub fn top_fn() {}
//     ^ def root-top
