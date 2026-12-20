// entry: rust.def.associated-type-binding
//
// A binding jumps only when its path is bare or `self::` and the nearest
// module declares the trait. A qualified path, or a trait from another
// module, gives what any other name gives.
pub trait Iterator {
    type Item;
    //   ^ def local-item
}

pub trait Stream {
    type Item;
}

pub fn local(_: impl Iterator<Item = u8>) {}
//                            ^ jump local-item
pub fn std_iterator(_: impl std::iter::Iterator<Item = u8>) {}
//                                              ^ nothing
pub fn stream(_: impl futures::Stream<Item = u8>) {}
//                                    ^ nothing

mod other {
    pub trait Iterator {
        type Next;
    }
}

mod inner {
    use crate::other::Iterator;
    pub fn imported(_: impl Iterator<Item = u8>) {}
    //                               ^ nothing
}

mod uses_std {
    pub fn prelude(_: impl Iterator<Item = u8>) {}
    //                              ^ nothing
}

pub fn body() {
    use crate::other::Iterator;
    let _: Option<Box<dyn Iterator<Item = u8>>> = None;
    //                             ^ nothing
}
