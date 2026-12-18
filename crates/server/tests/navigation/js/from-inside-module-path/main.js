// entry: js.imp.from-inside-module-path
//
// The import clause is split at the last `from`, which here is inside the
// module path "./fromEnv". The reader gets a list, not a jump.
import { fromEnv } from "./fromEnv";
import { load } from "./load";

export const settings = fromEnv();
//                      ^ list fromEnv

// Control: the same import where the path has no `from` in it jumps.
export const data = load();
//                  ^ jump load
