// entry: rust.imp.glob-use
//
// The glob cannot supply `str`, so its methods keep their cards.
use crate::model::*;

fn width(s: &str) -> usize {
    s.chars().count()
//    ^ outside
}

// A glob in a nested group is not read, so it may supply `str`.
mod nested {
    use crate::{model::*, other::{refund}};

    fn width(s: &str) -> usize {
        s.chars().count()
//        ^ nothing
    }
}
