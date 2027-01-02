// entry: ts.def.enum-members-not-definitions
import { Gadget, Widget } from "@scope/pkg";
Widget();
// ^ outside
let w: Widget;
//      ^ outside
Gadget();
// ^ outside
