// entry: rust.imp.pub-use-reexport
//
// The derive macro and the trait share the name, as in bevy.
pub use attrs::Component;
pub trait Component {}
//        ^ def component-trait
