// entry: rust.imp.glob-use
//
// As tokio's `cfg_fs! { pub mod fs; }`: a macro call declares the module.
macro_rules! cfg_any {
    ($($item:item)*) => { $($item)* };
}

cfg_any! {
    pub mod inner;
}
