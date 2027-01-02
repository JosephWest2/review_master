// entry: js.mem.untracked-writes
//
// `assign` is Object.assign under another name, so this call replaces
// lib.run. The reader should see both the export and the replacement.
const lib = require("./lib");
const assign = Object.assign;
assign(lib, { run() {} });
//            ^ def replacement
lib.run();
//  ^ list original, replacement

// A bound helper stored in a variable names its target before the call.
const extend = Object.assign.bind(null, lib);
extend({ start() {} });
//       ^ def replacement-start
lib.start();
//  ^ list original-start, replacement-start

// The key of a property, not a declaration by itself.
function impl() {}
extend({ halt: impl });
//       ^ def replacement-halt
lib.halt();
//  ^ list original-halt, replacement-halt

const define = Object.defineProperty.bind(null, lib);
define("pause", { value() {} });
//      ^ def replacement-pause
lib.pause();
//  ^ list original-pause, replacement-pause

// A bound helper on a local object writes nothing to lib, so its key is
// an ordinary property name, not a replacement for lib.idle.
const local = {};
const fill = Object.assign.bind(null, local);
fill({ idle: impl });
//     ^ list original-idle
lib.idle();
//  ^ jump original-idle

// Control: the same write through Object.assign itself.
Object.assign(lib, { stop() {} });
//                   ^ def replacement-stop
lib.stop();
//  ^ list original-stop, replacement-stop
