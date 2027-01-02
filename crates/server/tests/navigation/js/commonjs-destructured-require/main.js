// entry: js.imp.commonjs-destructured-require
//
// `const { a, b: c } = require("./m")` binds what the module exports, so a
// use jumps to the declaration there. A binding the reader cannot be sure of
// jumps to the local line instead.
const { read, write: save, close, size } = require("./dep");
//                   ^ def save
//                                ^ def size
const { open } = require("./lib");
const { flush } = require("./other.cjs");
const write = require("./dep").write;

use(read);
//  ^ jump read
save();
// ^ jump helper
close();
//  ^ jump close
flush();
//  ^ jump flush
write();
//  ^ jump helper

// A directory's index.js.
open();
// ^ jump open

// `size: 3` declares nothing to jump to.
use(size);
//  ^ jump size

// A package: the local line.
const { join } = require("path");
//      ^ def join
use(join);
//  ^ jump join

// A binding that can be reassigned.
let { read: again } = require("./dep");
//          ^ def again
again = () => {};
use(again);
//  ^ jump again

// Inside a function or a block the require may not run.
function later() {
    const { read: inner } = require("./dep");
    //            ^ def inner
    return inner;
    //     ^ jump inner
}

// A computed key, a default value or a non-literal path.
const { ["read"]: computed } = require("./dep");
//                ^ def computed
use(computed);
//  ^ jump computed
const { close: shut = null } = require("./dep");
//             ^ def shut
use(shut);
//  ^ jump shut
const path = "./dep";
const { read: dynamic } = require(path);
//            ^ def dynamic
use(dynamic);
//  ^ jump dynamic

module.exports = { later };
