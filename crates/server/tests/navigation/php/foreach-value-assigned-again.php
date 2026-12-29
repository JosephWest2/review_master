<?php
// entry: php.def.function-wide-variables
//
// A `foreach` value written `&$x` or inside `[…]` declares `$x` for the
// loop. Where the function assigns `$x` elsewhere too, the loop is one more
// assignment, and a read lists them all.
function resort($rows, $fallback) {
    foreach ($rows as &$row) {
//                      ^ def loop-row
        $row = $fallback;
//       ^ def body-row
        echo $row;
//            ^ list loop-row, body-row
    }
    foreach ($rows as [$name, $size]) {
//                      ^ def loop-name
//                             ^ def loop-size
        if ($size) {
            $name = 'x';
//           ^ def body-name
        }
        echo $name, $size;
//            ^ list loop-name, body-name
//                   ^ jump loop-size
    }
}

// A plain value is its loop's own, also where the body assigns it.
function plain($rows) {
    foreach ($rows as $row) {
//                     ^ def plain-row
        echo $row;
//            ^ jump plain-row
        $row = 1;
    }
}
