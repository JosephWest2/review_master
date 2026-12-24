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

// A clause that assigns its variable again reads either.
function unwrap($e) {
//               ^ def unwrap-param
    try {
        run();
    } catch (Exception $e) {
//                      ^ def unwrap-catch
        $e = $e->getPrevious();
//       ^ def unwrap-again
        throw $e;
//             ^ list unwrap-catch, unwrap-again
    } catch (Error $e) {
//                  ^ def unwrap-error
        throw $e;
//             ^ jump unwrap-error
    }
}
