// entry: rust.imp.glob-use
//
// A macro can declare items, so this module's names are not all known.
macro_rules! declare {
    () => {
        pub fn price() {}
    };
}
declare!();
pub fn made() {}
//     ^ def made
