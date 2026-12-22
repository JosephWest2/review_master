<?php
// entry: php.def.constants-not-indexed
namespace A2 {
    const MX = 1;
//        ^ def a2-mx
    echo MX;
//       ^ jump a2-mx
}
