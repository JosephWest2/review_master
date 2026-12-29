// entry: rust.imp.glob-use
//
// `super` in an inline module is this file, not its parent. A glob in an
// inline module is not followed, so this stays the list.
use crate::model::*;

mod deep {
    use super::*;

    fn sell() {
        price();
//      ^ list price, other-price, local-price
    }
}
