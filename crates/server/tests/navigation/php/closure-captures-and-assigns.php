<?php
// entry: php.def.function-wide-variables
//
// A closure that captures `$x` with `use ($x)` and also assigns `$x`: a read
// inside can mean either value, so it lists the declaration the capture
// names and the closure's assignments. Laravel's `HasAttributes` reads
// `$cast` this way before `[$cast, $arguments] = …`.
function casts($casts) {
    foreach ($casts as $cast) {
//                      ^ def loop-cast
        $make = function () use ($cast) {
//                                ^ jump loop-cast
            echo $cast;
//                ^ list loop-cast, inner-cast
            [$cast, $arguments] = explode(':', 'a:b');
//            ^ def inner-cast
            return $cast;
//                  ^ list loop-cast, inner-cast
        };
    }
}

// With `use (&$total)` the closure assigns that same variable.
function sum() {
    $total = 0;
    return function () use (&$total) {
        $total = 1;
//       ^ def ref-total
        return $total;
//              ^ jump ref-total
    };
}

// A closure inside one that captures and assigns `$x` captures that same
// mix; one that only captures keeps the capture's answer.
function nest($x, $y) {
//             ^ def nest-x
//                 ^ def nest-y
    return function () use ($x, $y) {
        $x = 2;
//       ^ def nest-inner
        echo $y;
//            ^ jump nest-y
        return function () use ($x) {
//                               ^ list nest-x, nest-inner
            return $x;
//                  ^ list nest-x, nest-inner
        };
    };
}

// An arrow function reads the closure's variables, and an assignment inside
// it stays there.
function arrow($y, $z) {
//              ^ def arrow-y
//                  ^ def arrow-z
    return function () use ($y, $z) {
        $y = 3;
//       ^ def arrow-inner
        $f = fn () => $y;
//                     ^ list arrow-y, arrow-inner
        $g = fn () => $z = 4;
        return $z;
//              ^ jump arrow-z
    };
}

// A parameter of a closure inside one is its own declaration, as in
// Laravel's `operatorForWhere`.
function where($value) {
    return function ($item) use ($value) {
        $value = (string) $value;
        return array_filter([$item], function ($value) {
//                                              ^ def own-value
//                                              ^ jump own-value
            return $value;
//                  ^ jump own-value
        });
    };
}
