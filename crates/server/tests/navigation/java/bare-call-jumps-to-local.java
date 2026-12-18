// entry: java.def.bare-call-jumps-to-local
//
// In Java, methods and variables live in separate namespaces. `size()` calls
// the method even where a local variable named size is in scope.
class Basket {
    int size() { return 3; }
    //  ^ def method

    int total() {
        int size = 2;
        //  ^ def local
        return size() + size;
        //     ^ jump method; known failure: gets jump local
        //              ^ jump local
    }

    // Control: the same call with no local of that name.
    int count() {
        int n = 2;
        return size() + n;
        //     ^ jump method
    }
}
