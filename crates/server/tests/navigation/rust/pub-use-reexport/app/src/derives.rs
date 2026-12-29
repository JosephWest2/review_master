// entry: rust.imp.pub-use-reexport
//
// A derive names a macro, never the trait of the same name.
use dep::component::Component;
//                  ^ list component-trait

#[derive(Component)]
//       ^ jump derive-component; known failure: gets list component-trait
struct Player;

// `#[default]` is built in: an imported function of that name is not it.
use dep::default;

#[derive(Default)]
enum Mode {
    #[default]
//    ^ nothing; known failure: gets list dep-default
    Off,
}

fn mode() -> Mode {
    default()
}

// As `alloc` derives `core::fmt::Debug`: the module, not followed, binds the
// name with its own `use`, which keeps the list.
use attrs::fmt::{self, Debug};

#[derive(Clone, Debug)]
//              ^ jump fmt-debug-macro or list fmt-debug-macro; known failure: gets list fmt-debug-trait
struct Shown;

// A trait in an `impl` is a type, never the derive macro.
impl Debug for Shown {}
//   ^ jump fmt-debug-trait

// A derive inside `cfg_attr` names the macro too.
#[cfg_attr(test, derive(Component))]
//                      ^ jump derive-component; known failure: gets list component-trait
struct Gated;
