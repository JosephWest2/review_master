<?php
// entry: php.def.constants-not-indexed
//
// A constant `define`d in more than one place is a list, unless the use's
// own file has the only `define` that reaches it: before the use, and not
// in a block the use is outside of.
define('ROOT', __DIR__);
//      ^ def boot-root
echo ROOT;
//   ^ jump boot-root

if (!defined('MODE')) {
    define('MODE', 'web');
//          ^ def boot-mode
    echo MODE;
//       ^ jump boot-mode
}
echo MODE;
//   ^ list boot-mode, cli-mode

function early() {
    return LATE;
//         ^ list boot-late, cli-late
}
define('LATE', 1);
//      ^ def boot-late

// Only the first argument names the constant.
define('LABEL', 'MODE');
//               ^ plain text

if ($argc > 1) define('SHORT', 1);
//                     ^ def boot-short
echo SHORT;
//   ^ list boot-short, cli-short

// `$ROOT` is a variable and never the constant, and the other way round.
function paths($ROOT) {
//              ^ def var-root
    echo $LATE;
//        ^ nothing
    return $ROOT . ROOT;
//          ^ jump var-root
//                 ^ jump boot-root
}

// In a string, `[LATE]` after a bare variable is a plain key and `${LATE}` is
// the variable. In braces the key is the constant.
$row = ['LATE' => 1];
echo "$row[LATE] ${LATE}";
//         ^ nothing
//                 ^ nothing
echo "{$row[LATE]}";
//          ^ jump boot-late
echo \MODE;
//    ^ list boot-mode, cli-mode
echo \SOLE;
//    ^ jump sole
