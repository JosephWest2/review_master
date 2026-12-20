<?php
// entry: php.imp.use-in-extends-implements-instanceof
//
// `use Lib\Base;` makes Base mean Lib\Base in this file, even though the
// file's own namespace App also has a Base.
namespace App;

use Lib\Base;
use Lib\Shape;

class Child extends Base implements Shape {
    //              ^ jump lib-base
    //                                  ^ jump lib-shape
    function check($x) {
        return $x instanceof Base;
        //                   ^ jump lib-base
    }

    // Control: the imported name in a parameter type.
    function make(Base $b) {
        //        ^ jump lib-base
        return $b;
    }
}
