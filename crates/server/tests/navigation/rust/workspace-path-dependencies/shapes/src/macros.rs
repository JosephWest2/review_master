// Named at the crate's root, `shapes::draw`, beside the function of that name.
#[macro_export]
macro_rules! draw {
//           ^ def draw-macro
    ($($t:tt)*) => {};
}

// Beside a function of that name that lib.rs re-exports.
#[macro_export]
macro_rules! fill {
//           ^ def fill-macro
    ($($t:tt)*) => {};
}
