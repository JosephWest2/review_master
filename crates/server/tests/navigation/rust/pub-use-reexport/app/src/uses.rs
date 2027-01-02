// entry: rust.imp.pub-use-reexport
//
// From another crate, through a named `pub use` and a glob `pub use`.
use dep::{checkout, Thing};

fn buy(_: Thing) {
//        ^ jump thing
    checkout();
//  ^ jump checkout
}

// `Maker` is both the struct and the function `pub use` brings in.
use dep::Maker;

fn make() -> u8 {
    Maker(1)
//  ^ jump maker-fn; known failure: gets list maker-struct, maker-fn
}

// The glob supplies the attribute and the function beside the modules of
// the same names.
use dep::{gadget, traced};

#[traced]
//^ list attrs-traced
fn step() {
    let _ = gadget;
//          ^ list attrs-gadget
}

// A type parameter shadows the import, also in the impl's own header.
pub struct Wrap<T>(T);
impl<Thing: Clone> Wrap<Thing> {
//   ^ def thing-param
//                      ^ jump thing-param; known failure: gets list thing-param, thing
    fn get(&self) -> Thing {
//                   ^ jump thing-param; known failure: gets list thing-param, thing
        self.0.clone()
    }
}

// An associated type is not in scope by its bare name.
pub trait Holder {
    type Thing;
}
impl Holder for Thing {
//              ^ jump thing
    type Thing = u8;
}

// In a macro's tokens a field named like an import is not the import.
macro_rules! keep {
    ($($t:tt)*) => {};
}
pub struct Pair {
    pub Thing: u8,
//      ^ def pair-thing
}
fn tokens() {
    keep!(Pair { Thing: 1 });
//               ^ list pair-thing
    keep!(Thing::default());
//        ^ jump thing
    // A name before `::` is a type, here the struct and not the function.
    keep!(Maker::new());
//        ^ jump maker-struct
}
