<?php
// entry: php.imp.use-function-and-const
//
// `use function Pricing\total;` makes total() mean Pricing\total in this
// file, even though the file's own namespace App also has a total().
namespace App;

use function Pricing\total;

total();
// ^ jump ptotal

// Control: a function this file does not import resolves in its namespace.
helper();
// ^ jump helper

// A built-in imported by `use function` comes from outside the repository.
use function strlen;

strlen('x');
// ^ outside

// A function behind a `function_exists` guard, as in Laravel's
// Illuminate\Support\enum_value, is not read yet. It is never called outside.
use function Support\enum_value;

enum_value(1);
// ^ jump guarded; known failure: gets nothing
