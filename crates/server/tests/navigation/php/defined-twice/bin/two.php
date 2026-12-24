<?php
// entry: php.def.constants-not-indexed
namespace Two;

define('SPLIT', 2);
//      ^ def two-split
const OWN = 2;
//    ^ def two-own
echo OWN;
//   ^ jump two-own
