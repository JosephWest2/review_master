<?php
// entry: php.def.constants-not-indexed
namespace Billing;

use App\Tax;
use App\Suit;
use App\Child;
use Vendor\Outside;

class Run {
    public function go($tax) {
        $local = Tax::RATE + Tax::DOUBLE + Suit::Hearts + Tax::class;
//                    ^ jump rate
//                                ^ jump double
//                                               ^ jump hearts
//                                                             ^ nothing
        $inherited = Child::RATE;
//                          ^ list rate, other-rate
        $outside = Outside::RATE;
//                          ^ outside
        $dynamic = $cls::RATE;
//                       ^ list rate, other-rate
        return $tax->GLOBAL_LIMIT;
//                   ^ nothing
    }
}
