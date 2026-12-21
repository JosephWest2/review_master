<?php
// entry: php.def.constants-not-indexed
// In namespace `App`, PHP's lookup takes `App\LIMIT` before the global
// `LIMIT` that two files `define`.
namespace App;

const LIMIT = 5;
//    ^ def ns-limit
//    ^ jump ns-limit
echo LIMIT;
//   ^ jump ns-limit
