// entry: rust.imp.pub-use-reexport
use proc_macro::TokenStream;

#[proc_macro_attribute]
pub fn traced(_: TokenStream, item: TokenStream) -> TokenStream {
//     ^ def attrs-traced
    item
}

pub fn gadget() {}
//     ^ def attrs-gadget

#[proc_macro_derive(Component)]
pub fn derive_component(item: TokenStream) -> TokenStream {
//     ^ def derive-component
    item
}
