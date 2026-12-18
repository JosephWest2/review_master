// entry: js.def.destructuring-key
//
// In `const { name: label } = opts` the key `name` is a property of opts.
// Only label is declared. A local named name elsewhere is unrelated.
function show(opts) {
    const { name: label } = opts;
    //      ^ nothing; known failure: gets jump local
    //            ^ def label
    const name = 1;
    //    ^ def local
    return label + name;
    //     ^ jump label
}

// The same in a parameter, with a parameter named after the key.
function grow({ size: s }, size) {
    //          ^ nothing; known failure: gets jump size
    //                     ^ def size
    return s + size;
}

// Control: a key that matches nothing in scope.
function pick(opts) {
    const { kind: k } = opts;
    //      ^ nothing
    return k;
}
