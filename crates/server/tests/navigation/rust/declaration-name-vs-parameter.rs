// entry: rust.def.declaration-name-vs-variable
//
// A function's own name is its declaration, even when a parameter has the
// same name (tokio's `fn seek<S>(seek: &mut S, ...)` and
// `fn fmt(&self, fmt: &mut Formatter)`). A method gives the list every
// method declaration gives.
fn seek(seek: i32) -> i32 {
// ^ def fn
// ^ jump fn
//      ^ def param
    seek
//  ^ jump param
}

struct Timer;
impl Timer {
    fn fmt(&self, fmt: i32) -> i32 {
    // ^ def method
    // ^ list method
    //            ^ def method-param
        fmt
    //  ^ jump method-param
    }
}

fn main() { seek(1); }
//          ^ jump fn
