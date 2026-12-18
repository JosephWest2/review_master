// entry: cs.def.named-arguments-and-initializer-members
//
// In `Foo(count: count)` the label is Foo's parameter, and in
// `new W { Name = Name }` the left Name is the member W.Name. Only the right
// side of each is the local parameter.
class W { public string Name; }
//                      ^ def member

class Calls {
    static int Foo(int count) => count;
    //                 ^ def foo-param

    static int Run(int count, string Name) {
        //             ^ def count
        //                           ^ def name-param
        var w = new W { Name = Name };
        //              ^ jump member; known failure: gets jump name-param
        //                     ^ jump name-param
        return Foo(count: count);
        //         ^ jump foo-param; known failure: gets jump count
        //                ^ jump count
    }

    // Control: with no namesake in scope, the member gives a list that
    // holds it and the label gets nothing. Neither is a wrong jump.
    static int Other(int n, string text) {
        var w = new W { Name = text };
        //              ^ list member
        return Foo(count: n);
        //         ^ nothing
    }
}
