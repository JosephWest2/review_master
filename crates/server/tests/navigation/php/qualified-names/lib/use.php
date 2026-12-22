<?php
// entry: php.imp.qualified-names
namespace Lib;
//        ^ nothing

use App\Models;
use Other\Thing;
//        ^ jump other-thing

$u = new \App\Models\User();
//                   ^ jump user
//            ^ nothing
\App\Models\User::find();
//          ^ jump user
\App\Models\helper();
//          ^ jump helper

new \App\Models\Report();
//              ^ jump report-class

// Neither a method nor a variable is named by a namespace.
\App\Models\find();
//          ^ nothing; known failure: gets list find-method
echo \App\Models\LIMIT;
//               ^ nothing; known failure: gets list limit-var

function save(\Other\User $user): \App\Models\User {}
//                   ^ jump other-user
//                                            ^ jump user
//             ^ nothing

// The first name is a `use` alias.
$v = new Models\User();
//              ^ jump user
//       ^ outside

// Relative to this file's namespace.
$t = new Sub\Thing();
//           ^ jump sub-thing
$l = new namespace\Local();
//                 ^ jump local
