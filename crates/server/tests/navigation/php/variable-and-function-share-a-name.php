<?php
// entry: php.def.variable-and-function-share-a-name
//
// In PHP a variable always has a `$`. `count(...)` is the built-in function,
// even on a line that assigns to `$count`. The index has no card for PHP
// built-ins, so nothing is right too.
function total($xs) {
    $count = count($xs);
    //^ def variable
    //       ^ outside or nothing
    return $count;
    //      ^ jump variable
}

// Control: the same call with no variable named count.
function size($xs) {
    $n = count($xs);
    //   ^ outside or nothing
    return $n;
}

// A call through a variable, `$f()`, is a use of the variable.
function apply($f) {
    //          ^ def callback
    return $f(1);
    //      ^ jump callback
}

// A property and a method of the same name, as in Laravel's GuardHelpers
// (`$user` and `user()`): `$this->user()` calls the method.
class Guard {
    protected $user;
    public function user() { return $this->user; }
    //              ^ def method
    public function check() { return $this->user() !== null; }
    //                                      ^ jump method
}
