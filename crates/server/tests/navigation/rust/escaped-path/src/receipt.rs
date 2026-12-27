// entry: rust.def.escaped-path-recovery
//
// Rust allows `_` among the digits of an escape. The grammar does not, and
// after an error this module could hold any name.
pub const PATH: &str = "rece\u{6_9}pt.rs";
