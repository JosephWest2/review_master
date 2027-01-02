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

fn through_self(_: impl self::Base<Item = u8>) {}
//                                 ^ jump trait-item

// Another `Base` owning an `Item` elsewhere in the file is not a trait's
// associated type.
mod other {
    #[allow(non_snake_case)]
    pub struct Base {
        pub Item: u8,
    }
}

#[allow(non_snake_case)]
struct Fields {
    Item: u8,
    // ^ def field
}

#[allow(non_snake_case)]
fn field(Base: Fields) -> u8 {
    Base.Item
    //   ^ list field
}

mod paths {
    #[allow(non_snake_case)]
    mod Base {
        pub struct Item;
        //         ^ def module-item
    }
    fn path(_: Base::Item) {}
    //               ^ list struct
}
