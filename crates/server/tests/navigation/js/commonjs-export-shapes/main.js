// entry: js.imp.commonjs-export-shapes
//
// `module.exports = …` written once at the top level, as an object, a
// declaration, a function or another module's exports, says what the module
// exports. A `require` of it jumps through that shape.
const api = require("./api");
const { render, parse, parse2, format } = require("./again");
const Widget = require("./Widget");
const { size } = require("./Widget");
const { Widget: Gadget } = require("./tools");
const factory = require("./factory");
const { mark } = require("./flagged");
const { ringA, ringB } = require("./ring-b");
//      ^ def localA
//             ^ def localB

api.render();
//  ^ jump render
use(render, parse, parse2, format);
//  ^ jump render
//          ^ jump parse
//                 ^ jump parse
//                         ^ jump format
new Widget();
//  ^ jump Widget
use(size);
//  ^ jump size
new Gadget();
//  ^ jump Widget
factory();
//  ^ jump factory.js
mark();
// ^ jump mark

// Spreads can overwrite an earlier key. The whole object stays local.
use(ringA, ringB);
//  ^ jump localA
//         ^ jump localB
