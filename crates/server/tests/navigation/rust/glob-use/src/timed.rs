// entry: rust.imp.glob-use
//
// A macro call here may declare a value `Clock`; the test module's glob
// is not one of this module's imports.
pub struct Clock<T = ()> {
//         ^ def clock
    pub at: T,
}

impl<T> Clock<T> {
    pub const TICK: u8 = 1;
}

crate::model::audit!();

#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use super::*;
}
