<?php
// entry: php.def.constants-not-indexed
//
// A repeated global `define` is PHP's last step for an unqualified constant.
// A `use const` and a `const` in the use's own namespace come first, and a
// `const` belongs to the namespace it is declared in, braced or not.
namespace A;

const UX = 1;
//    ^ def a-ux
