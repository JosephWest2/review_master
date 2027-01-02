// entry: rust.imp.pub-use-reexport
pub struct Error;
//         ^ def dep-error
// Not visible outside this crate.
pub(crate) type Result<T> = core::result::Result<T, Error>;
//              ^ def dep-result
