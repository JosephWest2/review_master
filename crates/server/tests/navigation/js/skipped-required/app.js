// entry: all.def.skipped-file-marks-side-incomplete
const { size: total } = require("./shop");
module.total = total();
//             ^ jump size; clear without other.js
const again = require("./via");
again.paint();
//    ^ jump paint; clear without other.js
//    ^ jump paint; marked without via.js
const { swap: change } = require("./plain");
//            ^ def local
module.change = change();
//              ^ jump local; marked without patch.js
