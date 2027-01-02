// entry: all.def.skipped-file-marks-side-incomplete
mod a;
pub fn letters(s: &str) -> usize { s.chars().count() }
//                                   ^ outside; clear without src/a.rs
//                                           ^ outside; clear without src/a.rs
