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
            //               ^ jump label; known failure: gets jump function
        }
    }
    return outer();
    //     ^ jump function
}

// Control: a label with no namesake. Today it gets nothing, not a wrong jump.
function walk(row) {
    loop: for (const v of row) {
    // ^ def free-label
        if (v < 0) break loop;
        //               ^ jump free-label; known failure: gets nothing
    }
}
