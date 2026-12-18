// entry: cpp.def.condition-declaration
//
// A declaration in an `if` condition is in scope from its own initializer
// to the end of the statement. So `value + 1` reads the new variable, not
// the outer one (which is legal C++, and usually a mistake).
int value = 0;
//  ^ def outer

int check() {
    if (int value = value + 1) {
        //  ^ def inner
        //          ^ jump inner
        return value;
        //     ^ jump inner
    }
    return value;
    //     ^ jump outer
}
