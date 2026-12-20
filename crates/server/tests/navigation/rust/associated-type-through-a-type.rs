// entry: rust.def.associated-type-through-a-type
//
// `T::Item` and `<T as Base>::Item` name the trait's associated type, but
// give a list of every type of that name instead.
struct Item;
//     ^ def struct

trait Base {
    type Item;
    //   ^ def trait-item
}

struct Holder;

impl Base for Holder {
    type Item = u8;
    //   ^ def impl-item
}

fn through<T: Base>(_: T::Item, _: <T as Base>::Item) {}
//                        ^ jump trait-item; known failure: gets list struct, impl-item
//                                              ^ jump trait-item; known failure: gets list struct, impl-item
