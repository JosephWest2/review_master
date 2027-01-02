<?php
// entry: php.mem.self-static-property
class Counter
{
    private static $count = 0;
//                  ^ def count
    public static $total = 0;
//                 ^ def total-property
    public $label = '';
//          ^ def label-property

    public static function total() {}
//                         ^ def total-method
    public function label() {}
//                  ^ def label-method

    public static function add($count)
//                              ^ def count-parameter
    {
        self::$count += $count;
//             ^ jump count
//                       ^ jump count-parameter
        static::$count++;
//               ^ jump count
        // A method of the same name is never named without a call.
        return static::$total + self::total();
//                      ^ jump total-property
//                                    ^ jump total-method
    }

    public function name()
    {
        return $this->label . $this->label();
//                    ^ jump label-property
//                                   ^ jump label-method
    }
}

function outside()
{
    $count = 1;
    $counter = new Counter();
//   ^ def counter
    $twice = $counter::$count;
//            ^ jump counter
    // Another class's property is never the local variable.
    return Counter::$count + $count;
//                   ^ list count
}

// Through `static::`, a subclass's redeclaration is read where the code runs
// in that subclass, so both are listed. `self::` is bound to its class.
class Base
{
    protected static $v = null;
//                    ^ def base-v
    protected static $w = 1;
//                    ^ def base-w

    public static function make() {}
//                         ^ def base-make

    public function get()
    {
        static::make();
//              ^ list base-make, child-make
        return static::$v . static::$w . self::$v;
//                      ^ list base-v, child-v
//                                   ^ jump base-w
//                                              ^ jump base-v
    }
}

class Middle extends Base {}

class Child extends Middle
{
    protected static $v = 1;
//                    ^ def child-v
    public static function make() {}
//                         ^ def child-make
}

