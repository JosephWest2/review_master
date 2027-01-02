// entry: all.def.break-continue-labels
//
// `break outer` names the label `outer:`, not the function named outer.
function outer() {}
//       ^ def function

function scan(rows) {
    outer: for (const row of rows) {
    // ^ def label
        for (const v of row) {
            if (v < 0) break outer;
            //               ^ jump label
        }
    }
    return outer();
    //     ^ jump function
}

// A label with no namesake.
function walk(row) {
    loop: for (const v of row) {
    // ^ def free-label
        if (v < 0) break loop;
        //               ^ jump free-label
    }
}

// Two loops in a row can use the same label.
function twice(rows) {
    retry: for (const r of rows) {
    // ^ def first-retry
        continue retry;
        //       ^ jump first-retry
    }
    retry: for (const r of rows) {
    // ^ def second-retry
        continue retry;
        //       ^ jump second-retry
    }
}
