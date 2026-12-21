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
