// entry: all.def.skipped-file-marks-side-incomplete
import { Brush } from "dry-paint";
let brush: Brush;
//         ^ jump brush; clear without other.ts
//         ^ jump brush; marked without types.d.ts
import { Roller as Wheel } from "wet-paint";
let wheel: Wheel;
//         ^ outside; clear without other.ts
