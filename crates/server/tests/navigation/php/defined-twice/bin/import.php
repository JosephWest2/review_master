<?php
// entry: php.def.constants-not-indexed
// The constant imported from `Vendor` is not the global `ALONE`.
namespace Three;

use const Vendor\ALONE;
use const SOLE;

echo ALONE;
//   ^ nothing; known failure: gets list alone
echo SOLE;
//   ^ jump sole
