<?php
// entry: all.def.skipped-file-marks-side-incomplete
//
// The index skips Sub.php (its last line is too long). A subclass there can
// redeclare `$count`, which `static::$count` then reads, so it is a list.
// Sub.php does not spell `total`, so `static::$total` still jumps.
class Counter
{
    protected static $count = 0;
//                    ^ def count
    protected static $total = 0;
//                    ^ def total

    public static function add()
    {
        static::$count++;
//               ^ list count
        static::$total++;
//               ^ jump total
    }
}
