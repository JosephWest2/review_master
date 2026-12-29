<?php
// entry: php.def.constants-not-indexed
if (!defined('SAVED')) {
    define('SAVED', 1);
//          ^ def b-saved
}
echo SAVED;
//   ^ list common-saved, a-saved, b-saved
