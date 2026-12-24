<?php
// entry: php.def.array-destructuring
//
// `[$a, $b] = …`, `list($a, $b) = …` and `foreach (… as [$a, $b])` assign
// each element's variable. A key before `=>` is read, not assigned.
function run($items, $key) {
//                     ^ def key-param
  [$first, $second] = $items;
//  ^ def first
  list($a, $b) = $items;
//      ^ def a
  [$key => $value, [$inner]] = $items;
//  ^ jump key-param
//          ^ def value
//                   ^ def inner
  echo $first, $a, $value, $inner;
//      ^ jump first
//              ^ jump a
//                  ^ jump value
//                          ^ jump inner
  foreach ($items as [$x, $y]) { echo $y; }
//                         ^ def y
//                                     ^ jump y
}

// A by-reference element or loop value is assigned like any other.
function refs($items) {
  [&$ref] = $items;
//   ^ def ref
  foreach ($items as &$each) {
//                     ^ def each
    if ($each) { list($part) = explode(':', $each); }
//       ^ jump each
  }
  return $ref;
//        ^ jump ref
}

// The right side reads the variable as it was before the assignment.
function swap($pair) {
//             ^ def pair-param
  [$pair, $rest] = explode(',', $pair);
//                               ^ jump pair-param
  return $pair;
//        ^ list pair-param
}

// A closure's `use ($v)` names the enclosing `$v`, even where the closure
// assigns `$v`. With `use (&$w)` the closure assigns that same `$w`.
function pluck($v) {
//              ^ def outer-v
  return function () use ($v, &$w) {
//                         ^ jump outer-v
//                              ^ jump inner-w
    [$v] = [$v];
//           ^ jump outer-v
    [$w] = [1];
//    ^ def inner-w
  };
}
