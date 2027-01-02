<?php
// entry: php.def.constants-not-indexed
//
// A skipped file marks a constant only where it spells the name and a
// `define` there could add to the answer.
const DEPTH = 1;
//    ^ def app-depth
echo DEPTH;
//   ^ list app-depth, other-depth; marked without other.php
define('MODE', 1);
//      ^ def app-mode
echo MODE;
//   ^ jump app-mode
const ALONE = 1;
//    ^ def alone
echo ALONE;
//   ^ jump alone; clear without other.php
function f($DEPTH) {
//          ^ def param
    return $DEPTH;
//          ^ jump param
}
class Tax {
    const RATE = 1;
//        ^ def rate
    function rate() { return self::RATE; }
//                                 ^ jump rate
}
