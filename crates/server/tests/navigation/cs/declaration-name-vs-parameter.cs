// entry: cs.def.declaration-name-vs-variable
//
// A method's or local function's own name is its declaration, even when a
// parameter has the same name. A parameter is still named by `nameof` in
// an attribute before the method (EF Core's
// `[return: NotNullIfNotNull(nameof(expression))]`).
using System.Diagnostics.CodeAnalysis;

class Visitor {
    void Visit(int Visit) {
    //   ^ def method
    //   ^ jump method
    //             ^ def param
        Visit = 1;
    //  ^ jump param
    }

    [return: NotNullIfNotNull(nameof(expression))]
    //                               ^ jump expression
    object Run(object expression) {
    //                ^ def expression
        int count(int count) { return count; }
        //  ^ def local
        //  ^ jump local
        //            ^ def local-param
        //                            ^ jump local-param
        return count(1);
        //     ^ jump local
    }
}
