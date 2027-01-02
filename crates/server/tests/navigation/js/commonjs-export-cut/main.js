// entry: js.imp.commonjs-export-shapes
//
// A module that uses its export object in any way the reader does not follow
// may export something else under each name, so a `require` of it jumps to
// the local line, as for a package.
const { one } = require("./in-function");
//      ^ def one
const { two } = require("./in-if");
//      ^ def two
const { three } = require("./set-before");
//      ^ def three
const { four } = require("./chained");
//      ^ def four
const { five } = require("./alias");
//      ^ def five
const { six } = require("./assign");
//      ^ def six
const { seven } = require("./twice");
//      ^ def seven
const { eight } = require("./call");
//      ^ def eight
const { nine } = require("./spread");
//      ^ def nine
const { ten } = require("./es");
//      ^ def ten
const { eleven } = require("./shadowed");
//      ^ def eleven
const { twelve } = require("./data.json");
//      ^ def twelve
const { five: copy } = require("./again");
//            ^ def copy
const { thirteen } = require("./rebound");
//      ^ def thirteen
const { fourteen } = require("./stale");
//      ^ def fourteen
const { fifteen } = require("./set-member-before");
//      ^ def fifteen
const { sixteen } = require("./through");
//      ^ def sixteen
const { seventeen } = require("./computed");
//      ^ def seventeen
const { eighteen: first } = require("./package");
//                ^ def first
const { extra } = require("./more");
//      ^ def extra
// Another file replaces the first two through calls, not the third.
const { nineteen, twenty, intact } = require("./overwritten");
//      ^ def nineteen
//                ^ def twenty

use(one, two, three, four, five, six);
//  ^ jump one
//       ^ jump two
//            ^ jump three
//                   ^ jump four
//                         ^ jump five
//                               ^ jump six
use(seven, eight, nine, ten, eleven, twelve);
//  ^ jump seven
//         ^ jump eight
//                ^ jump nine
//                      ^ jump ten
//                           ^ jump eleven
//                                   ^ jump twelve
use(copy);
//  ^ jump copy
use(thirteen, fourteen, fifteen, sixteen, seventeen, first, extra);
//  ^ jump thirteen
//            ^ jump fourteen
//                      ^ jump fifteen
//                               ^ jump sixteen
//                                        ^ jump seventeen
//                                                   ^ jump first
//                                                          ^ jump extra
use(nineteen, twenty, intact);
//  ^ jump nineteen
//            ^ jump twenty
//                    ^ jump intact
