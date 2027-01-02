<?php
// entry: php.def.constants-not-indexed
//
// Constants, class constants and enum cases are declarations. `self::RATE`
// and `Tax::RATE` jump to the constant of that class, through any `use`
// that names the class; `Tax::class` is the class's own name.
namespace App;

class Tax {
//    ^ def tax
    const RATE = 2, DOUBLE = self::RATE * 2;
//        ^ def rate
//                  ^ def double
//                                 ^ jump rate
    const RUN = 1;
//        ^ def run-const
    private $class;

    public function total() {
        return self::RATE + self::DOUBLE + self::RUN + self::class + static::RATE;
//                   ^ jump rate
//                                 ^ jump double
//                                               ^ jump run-const
//                                                           ^ nothing
//                                                                           ^ list rate
    }

    public function RUN() {}
}

class Other {
    const RATE = 3;
//        ^ def other-rate
}

class Child extends Tax {
    public function make() {
        return new Other(parent::RATE);
//                               ^ list rate, other-rate
    }
}

enum Suit {
//   ^ def suit
    case Hearts;
//       ^ def hearts
    case Spades;
}

const TOP = Tax::RATE;
//    ^ def top
//               ^ jump rate
const SAME = TOP;
//           ^ jump top
