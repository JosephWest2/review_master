<?php
// entry: php.def.constants-not-indexed
if (!defined('SAVED')) {
    define('SAVED', 1);
//          ^ def a-saved
//          ^ jump a-saved
}
echo SAVED;
//   ^ list common-saved, a-saved, b-saved
