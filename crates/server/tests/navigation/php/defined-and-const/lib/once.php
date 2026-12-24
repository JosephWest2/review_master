<?php
// entry: php.def.constants-not-indexed
// A class constant of the same name is not a global declaration.
define('ONCE', 1);
//      ^ def once
class Retry {
    const ONCE = 2;
    const SAVED = 2;
//        ^ def retry-saved
//        ^ list retry-saved
}
echo ONCE;
//   ^ jump once
