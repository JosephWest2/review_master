<?php
// entry: php.def.constants-not-indexed
define('ROOT', '/');
//      ^ def cli-root
define('MODE', 'cli');
//      ^ def cli-mode
define('LATE', 2);
//      ^ def cli-late
echo ROOT;
//   ^ jump cli-root
define('SHORT', 2);
//      ^ def cli-short
echo \SPLIT;
//    ^ list one-split, two-split
echo ALONE;
//   ^ jump alone
echo \ALONE;
//    ^ jump alone
