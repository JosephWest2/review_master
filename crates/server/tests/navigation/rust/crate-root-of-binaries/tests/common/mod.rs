// entry: rust.imp.crate-root-of-binaries
pub mod data;
use crate::common::data::sample;

pub fn helper() {
//     ^ def common-helper
    sample();
//  ^ jump common-sample
}
