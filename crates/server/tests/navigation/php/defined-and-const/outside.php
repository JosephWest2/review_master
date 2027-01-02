<?php
// entry: php.def.constants-not-indexed
// This `define` runs before the use, but the `const` in `lib/common.php` may
// come first.
define('SAVED', 1);
//      ^ def outside-saved
echo SAVED;
//   ^ list common-saved, block-saved, a-saved, b-saved, outside-saved
