<?php
// entry: php.def.constants-not-indexed
// A class constant of the same name is not a global declaration.
define('ONCE', 1);
//      ^ def once
class Retry {
    const ONCE = 2;
}
echo ONCE;
//   ^ jump once
