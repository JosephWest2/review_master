<?php
// entry: php.def.variable-and-function-share-a-name
//
// In PHP a variable always has a `$`. `count(...)` is the built-in function,
// even on a line that assigns to `$count`. The index has no card for PHP
// built-ins, so the right answer is nothing.
function total($xs) {
    $count = count($xs);
    //^ def variable
    //       ^ nothing; known failure: gets jump variable
    return $count;
    //      ^ jump variable
}

// Control: the same call with no variable named count.
function size($xs) {
    $n = count($xs);
    //   ^ nothing
    return $n;
}
