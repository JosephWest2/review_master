<?php
// entry: php.def.constants-not-indexed
namespace Other {
    use const App\LIMIT;

    echo LIMIT;
//       ^ list ns-limit, g1-limit, g2-limit
}

// A `const` in a braced namespace is found from other files too.
namespace {
    const SAVED = 1;
//        ^ def block-saved
}
