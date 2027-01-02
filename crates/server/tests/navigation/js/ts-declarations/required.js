// entry: ts.mem.namespace-members
// A name bound to a member of a `require` is declared there.
const Order = require("./n").Order;
//    ^ def order-binding
//    ^ jump order-binding
