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
