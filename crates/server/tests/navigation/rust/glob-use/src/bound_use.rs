// entry: rust.imp.glob-use
//
// A generic parameter and a loop's binding hide what a glob supplies.
use crate::bound::*;

fn zeros<const WIDTH: usize>() -> [u8; WIDTH] {
//             ^ nothing; known failure: gets list width
//                                     ^ nothing; known failure: gets list width
    for token in [1, 2] {
//      ^ nothing; known failure: gets list token-fn
        let _ = token;
    }
    [0; WIDTH]
}

fn fixed() -> [u8; WIDTH] {
//                 ^ jump width
    token();
//  ^ jump token-fn
    [0; WIDTH]
}

struct Shelf<Bin> {
//           ^ def shelf-bin
    bin: Bin,
//       ^ jump shelf-bin; known failure: gets list shelf-bin, impl-bin, bin-struct
}
impl<Bin> Shelf<Bin> {
//   ^ def impl-bin
//              ^ jump impl-bin; known failure: gets list shelf-bin, impl-bin, bin-struct
}
