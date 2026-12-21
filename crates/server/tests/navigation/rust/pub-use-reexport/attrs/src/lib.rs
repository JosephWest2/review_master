// entry: rust.imp.pub-use-reexport
use proc_macro::TokenStream;

#[proc_macro_attribute]
pub fn traced(_: TokenStream, item: TokenStream) -> TokenStream {
//     ^ def attrs-traced
    item
}

pub fn gadget() {}
//     ^ def attrs-gadget
