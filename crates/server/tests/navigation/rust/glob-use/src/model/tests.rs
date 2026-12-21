// entry: rust.imp.glob-use
//
// A child module's glob of its parent also brings in private items.
use super::*;

fn check(_: Hidden) {}
//          ^ jump hidden

// An attribute is a macro, never the module `test`.
#[test]
//^ nothing; known failure: gets list test-mod
fn runs() {
    // A binding in a pattern is new, not the module `time`.
    for (_, time) in [(1, 2)] {
//          ^ nothing; known failure: gets list time-mod
        let _ = time;
    }
}

// A parameter of the parent's alias is not an item of the parent.
struct W<T>(T);
//       ^ def w-t
impl<T: Clone> W<T> {
//   ^ def impl-t
    fn get(&self) -> T {
//                   ^ jump impl-t; known failure: gets list w-t, impl-t, alias-t
        self.0.clone()
    }
}
