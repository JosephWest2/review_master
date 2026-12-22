// entry: all.def.skipped-file-marks-side-incomplete
include!("a.rs");
pub fn letters(s: &str) -> usize { s.chars().count() }
//                                           ^ nothing
