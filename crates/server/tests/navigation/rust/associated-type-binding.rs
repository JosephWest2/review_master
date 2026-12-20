// entry: rust.def.associated-type-binding
//
// The name before `=` in `Base<Item = …>` is the trait's associated type,
// but a type of the same name in scope is found instead.
struct Item;
//     ^ def struct

trait Base {
    type Item;
    //   ^ def trait-item
}

fn bound(_: impl Base<Item = Item>) {}
//                    ^ jump trait-item; known failure: gets jump struct
//                           ^ jump struct
