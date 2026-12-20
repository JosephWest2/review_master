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

// The trait the module declares has no `Out` of its own: the binding names
// its supertrait's, so the other `Shape` in the file is not the answer.
mod shapes {
    pub trait Shape {
        type Out;
    }
}

pub trait Sup {
    type Out;
}

pub trait Shape: Sup {
    type Other;
}
pub fn supertrait(_: impl Shape<Out = u8>) {}
//                              ^ nothing

// A constant of the name is not the associated type.
mod constants {
    pub trait Shape2 {
        type Out;
    }
}

pub trait Shape2: Sup {
    const Out: u8;
}
pub fn constant(_: impl Shape2<Out = u8>) {}
//                             ^ nothing

// Only a trait declares the type: a disabled module of the name names the
// standard library's `Iterator`.
pub mod disabled {
    #[cfg(any())]
    mod Iterator {
        type Item;
    }
    pub fn f(_: impl Iterator<Item = u8>) {}
    //                        ^ nothing
}

// A function named for the trait declares no associated type.
mod function {
    use crate::shapes::Shape;
    pub fn Shape() {}
    pub fn bound(_: impl Shape<Out = u8>) {}
    //                         ^ nothing
}

mod first {
    pub trait Pair {
        type Out;
        //   ^ def first-out
    }
}

mod second {
    pub trait Pair {
        type Out;
        //   ^ def second-out
    }
    pub fn pair(_: impl Pair<Out = u8>) {}
    //                       ^ jump second-out; known failure: gets list first-out, second-out
}
