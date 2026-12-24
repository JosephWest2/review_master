// entry: all.def.skipped-file-marks-side-incomplete
//
// The index skips barrel.ts, middle.ts, badge.ts and menu.ts (each has a line
// that is too long): the barrel, the middle and the end of a chain, and a
// module's default. A name reached through one of them is a list marked
// "Index incomplete", never a jump to another declaration of the name.
// Plain is reached through none, so it still jumps.
import { Shown } from "./barrel";
import { Card } from "./cards";
import { Badge } from "./badges";
import Opener from "./menu";
import { Plain } from "./plain";

Shown();
// ^ list shown
Card();
// ^ list other-card
Badge();
// ^ list other-badge
Opener();
// ^ list other-opener
Plain();
// ^ jump plain
