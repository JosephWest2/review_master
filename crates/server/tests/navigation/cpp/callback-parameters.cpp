// entry: c.def.callback-parameters-in-c
//
// The same source as c/callback-parameters.c, as C++. The `count` in
// `int (*cb)(int count)` is not in scope in the body, and C++ gets this right.
int count;
//  ^ def global

int run(int (*cb)(int count)) {
    //                ^ def callback-param
    return count;
    //     ^ jump global
}

// The same with a parameter of run named count after the callback.
void each(void (*cb)(int count), int count) {
    //                   ^ def each-callback-param
    //                                   ^ def each-param
    cb(count);
    // ^ jump each-param
}

// Control: a callback parameter with another name.
int total;
//  ^ def total
int sum(int (*cb)(int n)) {
    return total;
    //     ^ jump total
}
