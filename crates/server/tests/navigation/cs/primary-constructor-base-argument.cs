// entry: cs.def.primary-constructor-parameter
//
// With a parameter named async, the grammar reads the base arguments as a
// second parameter list. They are still uses of the type's own parameters.
class Context(int dependencies, bool async) {}
//                                   ^ def context-async

class Cosmos(int dependencies, bool async) : Context(dependencies, async) {
    //           ^ def dependencies
    //                              ^ def async
    //                                                   ^ jump dependencies
    //                                                                 ^ jump async
    public int Count = dependencies;
    //                 ^ jump dependencies
}
