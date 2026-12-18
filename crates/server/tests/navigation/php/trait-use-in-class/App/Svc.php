<?php
// entry: php.imp.trait-use-in-class
//
// `use Lib\Loggable;` at the top imports the trait, so `use Loggable;` inside
// the class means Lib\Loggable, not the App\Loggable beside this file.
namespace App;

use Lib\Loggable;

class Svc {
    use Loggable;
    //  ^ jump lib-trait; known failure: gets jump app-trait
}

// Control: the imported name in a parameter type.
function log(Loggable $l) {
    //       ^ jump lib-trait
    return $l;
}
