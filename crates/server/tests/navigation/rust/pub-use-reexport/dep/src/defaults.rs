// entry: rust.imp.pub-use-reexport
pub fn default<T: Default>() -> T {
//     ^ def dep-default
    T::default()
}
