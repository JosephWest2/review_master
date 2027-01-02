// entry: java.def.declaration-name-vs-variable
//
// A method's own name is its declaration, even when a parameter has the
// same name (Spring's `rollbackOnly(boolean rollbackOnly)`).
class Tx {
    void rollbackOnly(boolean rollbackOnly) {
    //   ^ def method
    //   ^ jump method
    //                        ^ def param
        if (rollbackOnly) {
    //      ^ jump param
            rollbackOnly(false);
        //  ^ jump method
        }
    }

    // Control: a method whose name no parameter shares.
    void commit(boolean force) {
    //   ^ def commit
    //   ^ jump commit
    }
}
