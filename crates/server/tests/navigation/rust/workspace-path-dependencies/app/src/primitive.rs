// entry: rust.imp.workspace-path-dependencies
//
// A type is never a module: with the module `str` imported, `&str` is still
// the primitive.
use shapes::{str, Circle};

pub fn length(text: &str, _: Circle) -> usize {
//                   ^ nothing; known failure: gets list shapes-str-module
    text.len()
}
