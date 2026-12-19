// entry: js.imp.from-inside-module-path
//
// The import clause is split at the last `from`, which here is inside the
// module path "./fromEnv". The reader should get a jump, as with any import
// that resolves, and gets a list instead.
import { fromEnv } from "./fromEnv";
import { load } from "./load";

export const settings = fromEnv();
//                      ^ jump fromEnv; known failure: gets list fromEnv

// Control: the same import where the path has no `from` in it jumps.
export const data = load();
//                  ^ jump load
