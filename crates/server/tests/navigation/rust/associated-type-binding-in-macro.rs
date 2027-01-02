// entry: rust.def.associated-type-binding-in-macro
//
// Inside a macro invocation or a `macro_rules!` body the binding is read
// as any other name, so it jumps to a type of the name in scope.
pub struct Item;
//         ^ def struct

pub trait Base {
    type Item;
    //   ^ def trait-item
}

macro_rules! boxed {
    ($t:ty) => {
        Box<dyn Base<Item = $t>>
        //           ^ jump trait-item; known failure: gets jump struct
    };
}

pub fn invoked() {
    let _ = std::mem::size_of::<Option<boxed!(u8)>>();
    vec![0u8; std::mem::size_of::<Box<dyn Base<Item = Item>>>()];
    //                                         ^ jump trait-item; known failure: gets jump struct
}
