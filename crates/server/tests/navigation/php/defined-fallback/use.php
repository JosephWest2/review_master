<?php
// entry: php.def.constants-not-indexed
namespace App;

use const PHP_OS;
//        ^ list os

if (stripos(PHP_OS, 'WIN') === 0) {
//          ^ list os
    @trigger_error('x', E_USER_DEPRECATED);
//                      ^ list deprecated
}
echo \PHP_OS, PHP_EOL, T_FN, T_ENUM, PLAIN, BRACED;
//    ^ list os
//            ^ list eol
//                     ^ list fn
//                           ^ list enum
//                                   ^ jump plain
//                                          ^ jump braced
