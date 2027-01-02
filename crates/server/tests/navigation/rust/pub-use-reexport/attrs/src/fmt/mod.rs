// entry: rust.imp.pub-use-reexport
//
// As in `core::fmt`: the derive macro is re-exported from an inline module.
pub trait Debug {}
//        ^ def fmt-debug-trait

pub(crate) mod macros {
    pub macro Debug($item:item) {
//            ^ def fmt-debug-macro
        /* compiler built-in */
    }
}
pub use macros::Debug;
