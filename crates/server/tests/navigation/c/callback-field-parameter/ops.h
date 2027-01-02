// entry: c.def.callback-parameters-in-c
//
// A callback parameter outside a function, here in a field, names nothing
// a use in another file can reach.
struct ops {
    int (*find)(int key);
};
