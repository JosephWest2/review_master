<?php
// entry: php.def.member-name-vs-global-name
//
// A method's or property's own name is its declaration, even when a global
// function or class has the same name (WordPress's
// `WP_Query::get_posts()` beside `function get_posts()`, `public $is_home`
// beside `function is_home()`, and `PclZip::PclZip()`). It gives the list
// every PHP method declaration gives. A call still finds the function.
class WP_Query {
    public $is_home = false;
    //      ^ def property
    //      ^ list property

    public function get_posts() { return get_posts([]); }
    //              ^ def method
    //              ^ list method
    //                                   ^ jump fn
}

class Archive {
    public function PclZip($name) { return new PclZip(); }
    //              ^ def ctor
    //              ^ list ctor
    //                                         ^ jump class
}

function query_helper() {}
//       ^ def helper

class Local {
    public function query_helper() { return query_helper(); }
    //              ^ def same-file-method
    //              ^ list same-file-method
    //                                      ^ jump helper
}
