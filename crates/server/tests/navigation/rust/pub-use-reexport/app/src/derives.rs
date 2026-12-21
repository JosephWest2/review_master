// entry: rust.imp.pub-use-reexport
//
// A derive names a macro, never the trait of the same name.
use dep::component::Component;
//                  ^ list component-trait

#[derive(Component)]
//       ^ jump derive-component; known failure: gets list component-trait
struct Player;
