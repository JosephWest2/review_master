<?php
// entry: php.def.member-name-vs-global-name
//
// A variable assigned inside a method is a local, not a member: its own
// name jumps to itself even where a property of that name exists.
class Cart {
    public $total = 0;

    public function sum($items) {
        $total = count($items);
    //   ^ def local
    //   ^ jump local
        return $total;
    //          ^ jump local
    }
}
