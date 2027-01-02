<?php
// entry: php.def.constants-not-indexed
//
// PHP or an extension may supply a constant, and then a guarded `define` of
// it does not run. phpMyAdmin has `PHP_OS` in a test, and Moodle has
// `E_USER_DEPRECATED` for PHP 5.2. Only a use after it in the same block jumps.
function test() {
    define('PHP_OS', 'Windows');
//          ^ def os
    return PHP_OS;
//         ^ jump os
}
if (!defined('E_USER_DEPRECATED')) {
    define('E_USER_DEPRECATED', E_USER_WARNING);
//          ^ def deprecated
}
echo E_USER_DEPRECATED;
//   ^ list deprecated
if (!defined('ENT_HTML5')) define('ENT_HTML5', 48); else echo ENT_HTML5;
//                                 ^ def html5
//                                                            ^ list html5
defined('PHP_EOL') or define('PHP_EOL', "\n");
//                            ^ def eol
if (!defined('T_FN')):
    define('T_FN', 1);
//          ^ def fn
    echo T_FN;
//       ^ jump fn
endif;
switch (PHP_VERSION_ID) {
    case 80000:
        define('T_ENUM', 2);
//              ^ def enum
        echo T_ENUM;
//           ^ jump enum
}
echo PLAIN;
//   ^ jump plain
define('PLAIN', 1);
//      ^ def plain
