// entry: all.def.skipped-file-marks-side-incomplete
<?php
class Base {
    public static $size;
//                 ^ def base
    function read() { return static::$size; }
//                                    ^ list base, child
}
