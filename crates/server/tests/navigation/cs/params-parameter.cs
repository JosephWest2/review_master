// entry: cs.def.locals-and-parameters
//
// The grammar puts a params parameter directly on its list. It is a parameter
// like any other, and hides a primary-constructor parameter of the same name.
class Pack(int x) {
    //         ^ def primary-x
    static int Count(params int[] x) => x.Length;
    //                            ^ def params-x
    //                                  ^ jump params-x
    static int Sum(int a, params System.ReadOnlySpan<int> ys) {
        //                                                ^ def ys
        int First(params int[] x) => x[0];
        //                     ^ def local-x
        //                           ^ jump local-x
        return ys.Length + a;
        //     ^ jump ys
    }
    int Get() => x;
    //           ^ jump primary-x
}
