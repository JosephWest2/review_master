<?php
// entry: all.def.goto-labels
//
// `goto done` names the label `done:` in the same function.
function find($xs) {
    foreach ($xs as $x) {
        if ($x < 0) goto done;
        //               ^ jump label
    }
    done:
    // ^ def label
    return 0;
}
