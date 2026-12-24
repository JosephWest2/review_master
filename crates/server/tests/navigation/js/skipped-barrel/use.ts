// entry: all.def.skipped-file-marks-side-incomplete
import { Base } from "./barrel";
interface Child extends Base {}
//                      ^ jump base
