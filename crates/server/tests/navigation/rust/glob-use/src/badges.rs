// entry: rust.imp.glob-use
use crate::badge::Badge;

fn show() {
    let _ = vec![Badge];
//               ^ jump badge
}
