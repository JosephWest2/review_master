// entry: all.def.skipped-file-marks-side-incomplete
import { Deep } from "./chain";
Deep.run();
//   ^ list first
import { Hue as Tone } from "./hue";
function shade() {
  class Tone {}
  let red: Tone.Warm;
  //            ^ list warm
  return [Tone, red];
}
