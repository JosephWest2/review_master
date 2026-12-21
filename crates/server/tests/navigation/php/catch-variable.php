<?php
// entry: php.def.catch-variable
//
// A catch variable is assigned in its catch clause, so each clause's uses
// name its own, even beside a parameter of the same name.
function send($e) {
  try {
    deliver($e);
  } catch (\RuntimeException $e) {
//                            ^ def runtime
    log_error($e);
//             ^ jump runtime
  } catch (\LogicException | \TypeError $e) {
//                                       ^ def logic
    throw $e;
//         ^ jump logic
  }
}
