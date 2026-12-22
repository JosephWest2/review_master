<?php
// entry: php.imp.literal-relative-include
require('inc/helpers.php');
require_once __DIR__ . '/sub/more.php';

echo helper();
//   ^ jump helper
echo more();
//   ^ jump more
