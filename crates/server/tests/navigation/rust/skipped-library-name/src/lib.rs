// entry: all.def.skipped-file-marks-side-incomplete
include!("a.rs");
fn run() {
    "a".chars().count();
//              ^ nothing
}
