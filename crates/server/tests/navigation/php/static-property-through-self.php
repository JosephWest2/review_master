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
