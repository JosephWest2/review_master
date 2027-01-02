// entry: all.def.skipped-file-marks-side-incomplete
#[path = "../thing.rs"]
mod thing;
use crate::thing::hit;
fn main() {
    hit();
//  ^ jump nested
}
