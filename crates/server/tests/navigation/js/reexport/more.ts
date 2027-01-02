// entry: js.imp.reexport
import { alpha } from "./lib/partial";
import { beta } from "./lib/scoped";
import { dmod } from "./api";
import gamma2 from "./lib";
import { alpha as own } from "./lib/override";

// `some-package` may export `alpha` too, so the module is not certain.
export const a = alpha();
//               ^ list alpha

// The export list names the import, not the namespace member.
export const b = beta();
//               ^ jump beta

// `export * as dmod from "./d"` exports the module itself.
export const d = dmod;
//               ^ jump lib/d.js

// `export *` does not re-export `withdefault.ts`'s default, and the barrel
// has none of its own.
export const g = gamma2();
//               ^ nothing

import { fake } from "./lib/ambient";

// Only `./other` exports `fake`.
export const f = fake();
//               ^ nothing

export const o = own();
//               ^ jump own-alpha
