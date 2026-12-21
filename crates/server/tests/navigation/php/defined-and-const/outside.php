<?php
// entry: php.def.constants-not-indexed
// Outside `App` only the global `define`s can be in force.
namespace Other;

echo LIMIT;
//   ^ list g1-limit, g2-limit
