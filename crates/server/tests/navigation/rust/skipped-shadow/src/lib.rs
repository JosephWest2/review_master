// entry: all.def.skipped-file-marks-side-incomplete
mod a;
pub fn letters(s: &str) -> usize { s.chars().count() }
//                                   ^ nothing
//                                           ^ nothing
