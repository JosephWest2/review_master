<?php
// entry: php.def.constants-not-indexed
// A `define` is global from a namespace too.
namespace One;

define('SPLIT', 1);
//      ^ def one-split
define('ALONE', 1);
//      ^ def alone
const OWN = 1;
//    ^ def one-own
echo OWN;
//   ^ jump one-own
