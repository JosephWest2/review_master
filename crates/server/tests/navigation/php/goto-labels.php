<?php
// entry: all.def.goto-labels
//
// `goto done` names the label `done:` in the same function. In PHP the reader
// gets nothing on the label.
function find($xs) {
    foreach ($xs as $x) {
        if ($x < 0) goto done;
        //               ^ nothing
    }
    done:
    return 0;
}
