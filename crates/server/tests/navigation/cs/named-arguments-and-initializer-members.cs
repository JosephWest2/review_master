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
        //              ^ jump member
        //                     ^ jump name-param
        return Foo(count: count);
        //         ^ jump foo-param; known failure: gets nothing
        //                ^ jump count
    }

    // Control: with no namesake in scope. The right answers are the same
    // jumps. The named argument is not looked up in the callee yet.
    static int Other(int n, string text) {
        var w = new W { Name = text };
        //              ^ jump member
        return Foo(count: n);
        //         ^ jump foo-param; known failure: gets nothing
    }
}
