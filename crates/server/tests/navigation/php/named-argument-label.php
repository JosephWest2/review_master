<?php
// entry: php.def.named-argument-label
//
// In `array_slice([], length: 2)` the label names a parameter of
// array_slice, not the enclosing function's `$length`.
function g($length) {
    //      ^ def length
    return array_slice([], length: 2) + $length;
    //                     ^ outside or nothing; known failure: gets jump length
    //                                   ^ jump length
}

// Control: the same label with no parameter of that name.
function h($size) {
    return array_slice([], length: 2);
    //                     ^ outside or nothing
}
