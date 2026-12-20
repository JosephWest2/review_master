// entry: rust.def.associated-type-binding
//
// The name before `=` in `Base<Item = …>` is the trait's associated type,
// never a type of the same name in scope. A trait declared elsewhere, such
// as the standard library's `Iterator`, gives a list.
struct Item;
//     ^ def struct

trait Base {
    type Item;
    //   ^ def trait-item
}

fn bound(_: impl Base<Item = Item>) {}
//                    ^ jump trait-item
//                           ^ jump struct

fn boxed(_: Box<dyn Base<Item = u8>>) {}
//                       ^ jump trait-item

fn clause<T>(_: T)
where
    T: Base<Item = Item>,
    //      ^ jump trait-item
{
}

fn outside(_: impl Iterator<Item = Item>) {}
//                          ^ list struct
