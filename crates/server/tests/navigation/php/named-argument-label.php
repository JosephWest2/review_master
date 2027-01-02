<?php
// entry: php.def.named-argument-label
//
// In `array_slice([], length: 2)` the label names a parameter of
// array_slice, not the enclosing function's `$length`.
function g($length) {
    //      ^ def length
    return array_slice([], length: 2) + $length;
    //                     ^ outside or nothing
    //                                   ^ jump length
}

// Control: the same label with no parameter of that name.
function h($size) {
    return array_slice([], length: 2);
    //                     ^ outside or nothing
}

// A function in the repository says which parameter the label is.
function total($count) {
    //              ^ def total-count
    return $count;
}

function k($count) {
    return total(count: 1) + $count;
    //           ^ jump total-count; known failure: gets nothing
}
