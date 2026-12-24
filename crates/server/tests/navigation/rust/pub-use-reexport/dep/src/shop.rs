// entry: rust.imp.pub-use-reexport
pub fn checkout() {}
//     ^ def checkout
#[allow(unused_macros)]
macro_rules! hidden {
//           ^ def hidden-mac
    () => {};
}

#[macro_export]
macro_rules! ring_up {
//           ^ def ring-up
    () => {};
}
