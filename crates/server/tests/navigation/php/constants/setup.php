<?php
// entry: php.def.constants-not-indexed
//
// `define('NAME', …)` declares a global constant wherever the call is.
class Setup {
    public function boot() {
        define('GLOBAL_LIMIT', 10);
//              ^ def global-limit
        // A name built at run time, or one in a namespace, is not read.
        define("PREFIX_$suffix", 1);
//              ^ plain text
        define('App\LIMIT', 1);
//              ^ plain text
    }
}

function limit() {
    return defined('GLOBAL_LIMIT') ? GLOBAL_LIMIT : 0;
//                  ^ plain text
//                                   ^ list global-limit
}
