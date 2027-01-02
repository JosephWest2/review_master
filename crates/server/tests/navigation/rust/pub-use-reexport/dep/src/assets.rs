// entry: rust.imp.pub-use-reexport
//
// As in bevy's tests: a derive whose name a test module gets through
// `use super::*`, from a module that imports the trait.
#[allow(unused_imports)]
use crate::component::Component;

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Component)]
//           ^ jump derive-component; known failure: gets list component-trait
    struct Pet;
}
