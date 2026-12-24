// entry: rust.imp.glob-use
//
// serde's `$(impl Visitor for $t {})*`: a name in a repetition is as unknown as
// any other in a macro, so the module's glob does not turn its jump into a list.
use crate::visits::Visit;

macro_rules! visits {
    ($($t:ty)*) => {
        $(impl Visit for $t {})*
//             ^ jump visit
    };
}
visits!(u8 u16);
