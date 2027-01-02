// entry: all.def.skipped-file-marks-side-incomplete
<?php
use App\Models as M;
$item = new M\Thing();
//            ^ jump thing; marked without Misc.php
