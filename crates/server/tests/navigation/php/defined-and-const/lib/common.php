<?php
// entry: php.def.constants-not-indexed
//
// A global constant declared by `const` in one file and by `define` in two
// others is a list of all three, at each use and at each declaration. Drupal
// declares `SAVED_NEW` this way, with fallback `define`s in two tests.
const SAVED = 1;
//    ^ def common-saved
//    ^ list common-saved, a-saved, b-saved
echo SAVED;
//   ^ list common-saved, a-saved, b-saved
