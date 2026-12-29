// entry: rust.imp.pub-use-reexport
//
// A derive through a glob names the macro, not the trait the glob supplies.
use dep::component::*;

#[derive(Component)]
//       ^ jump derive-component; known failure: gets list component-trait
struct Pet;
