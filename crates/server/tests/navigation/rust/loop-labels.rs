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
        //     ^ jump label
    }
    outer
//  ^ jump local
}

// With only the function in scope.
fn repeat() {
    'outer: loop {
    // ^ def label-2
        break 'outer;
        //     ^ jump label-2
    }
}

// A label with no namesake.
fn spin() {
    'spin_loop: loop {
    //  ^ def free-label
        break 'spin_loop;
        //      ^ jump free-label
    }
}

// Two loops in a row can use the same label.
fn twice() {
    'retry: loop {
    // ^ def first-retry
        break 'retry;
        //     ^ jump first-retry
    }
    'retry: loop {
    // ^ def second-retry
        break 'retry;
        //     ^ jump second-retry
    }
}
