// entry: rust.imp.glob-use
// The library and the binary both declare `both`, so its `super` is either.
mod both;
pub fn top_fn() {}
//     ^ def lib-top
