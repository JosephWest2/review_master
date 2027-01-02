<?php
// entry: php.def.constants-not-indexed
if (!defined('SAVED')) {
    define('SAVED', 1);
//          ^ def a-saved
//          ^ list common-saved, a-saved
}
echo SAVED;
//   ^ list common-saved, a-saved, b-saved
