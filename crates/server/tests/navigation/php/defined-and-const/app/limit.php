<?php
// entry: php.def.constants-not-indexed
// PHP takes `App\LIMIT` before the global `LIMIT` that two files `define`.
// Namespaces are not compared, so a use lists them all.
namespace App;

const LIMIT = 5;
//    ^ def ns-limit
echo LIMIT;
//   ^ list ns-limit, g1-limit, g2-limit
