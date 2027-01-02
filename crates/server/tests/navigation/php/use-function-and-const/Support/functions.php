<?php
namespace Support;

if (! function_exists('Support\enum_value')) {
    function enum_value($value) { return $value; }
    //       ^ def guarded
}
