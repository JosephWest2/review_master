pub fn compute() {}
//     ^ def compute
// Private, so other crates cannot name it, as tokio's `mod interval` in `time`.
mod scale;
//  ^ def private-scale
