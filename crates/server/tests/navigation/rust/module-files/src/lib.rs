// entry: rust.imp.glob-use
//
// `stray` is the inline module; `src/stray.rs` is declared by no `mod`.
mod stray {
    pub fn s() {}
//         ^ def inline-s
}
mod user;
// The library and the binary both declare `both`, so its `super` is either.
mod both;
pub fn top_fn() {}
//     ^ def lib-top
