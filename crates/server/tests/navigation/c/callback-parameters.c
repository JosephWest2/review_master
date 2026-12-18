// entry: c.def.callback-parameters-in-c
//
// The `count` in `int (*cb)(int count)` names a parameter of the callback
// type. It is not in scope in run's body, so `count` there is the global.
int count;
//  ^ def global

int run(int (*cb)(int count)) {
    //                ^ def callback-param
    return count;
    //     ^ jump global; known failure: gets jump callback-param
}

// The same with a parameter of run named count after the callback.
void each(void (*cb)(int count), int count) {
    //                   ^ def each-callback-param
    //                                   ^ def each-param
    cb(count);
    // ^ jump each-param; known failure: gets list each-callback-param, each-param
}

// Control: a callback parameter with another name.
int total;
//  ^ def total
int sum(int (*cb)(int n)) {
    return total;
    //     ^ jump total
}
