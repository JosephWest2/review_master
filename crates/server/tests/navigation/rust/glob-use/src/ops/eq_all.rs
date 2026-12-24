// entry: rust.imp.glob-use
//
// diesel's `expression_methods/eq_all.rs`: a method declared in a macro is not
// the module of its name, which the glob supplies.
use crate::ops::*;

macro_rules! im {
    ($($t:ty)*) => {
        $(
            impl EqAll for $t {
                fn eq_all(self) {}
//                 ^ list eq-all-method, eq-all-module
            }
        )*
    };
}
im!(u8 u16);
