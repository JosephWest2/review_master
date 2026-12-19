// entry: rust.def.loop-labels
//
// `'outer:` labels a loop and `break 'outer` leaves it. The label is not the
// local variable or the function named outer.
fn outer() {}
// ^ def function

fn count() -> i32 {
    let outer = 1;
    //  ^ def local
    'outer: loop {
    // ^ def label
        break 'outer;
        //     ^ jump label; known failure: gets jump local
    }
    outer
//  ^ jump local
}

// With only the function in scope.
fn repeat() {
    'outer: loop {
    // ^ def label-2
        break 'outer;
        //     ^ jump label-2; known failure: gets jump function
    }
}

// Control: a label with no namesake. Today it gets nothing, not a wrong jump.
fn spin() {
    'spin_loop: loop {
    //  ^ def free-label
        break 'spin_loop;
        //      ^ jump free-label; known failure: gets nothing
    }
}
