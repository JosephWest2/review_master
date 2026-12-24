// entry: all.def.skipped-file-marks-side-incomplete
import { Shapes, Color } from "./barrel";
Shapes.area();
//     ^ jump area; marked without barrel.ts
//     ^ jump area; clear without other.ts
Color.Red;
//    ^ jump red; marked without barrel.ts
//    ^ jump red; clear without other.ts
let side: Shapes.Side;
//               ^ jump side; clear without other.ts
