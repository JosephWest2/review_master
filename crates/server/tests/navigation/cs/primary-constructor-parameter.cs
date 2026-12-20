// entry: cs.def.primary-constructor-parameter
//
// A primary-constructor parameter is in scope in the whole type. A member of
// the same name is a different declaration: an initializer and a base
// argument still see the parameter, a member body sees the member.
namespace Q {
    class Svc(int logger, string name, int Count, int count) {
        //        ^ def param
        //                       ^ def name
        //                                 ^ def Count-param
        //                                            ^ def count-param
        private readonly int logger = logger;
        //                   ^ def field
        //                            ^ jump param
        public int Count { get; } = Count;
        //         ^ def Count-property
        //                          ^ jump Count-param
        public int Total { get; } = count;
        //                          ^ jump count-param

        public int Log() => logger;
        //                  ^ jump field
        public int This() => this.logger;
        //                        ^ jump field
        public int Size() => Count + count;
        //                   ^ jump Count-property
        //                           ^ jump count-param
        public string Show() => name;
        //                      ^ jump name
        public string Other(string name) => name;
        //                                  ^ jump other-name
        //                         ^ def other-name
        public string Local() {
            var name = "local";
            //  ^ def local-name
            return name;
            //     ^ jump local-name
        }
        public System.Func<string> Later() => () => name;
        //                                          ^ jump name
        public string Nested() {
            return Inner();
            string Inner() => name;
            //                ^ jump name
        }
        System.Func<string> lazy = () => logger.ToString();
        //                               ^ jump param

        class Reader {
            public string name = "reader";
            //            ^ def reader-name
            public string Get() => name;
            //                     ^ jump reader-name
        }
    }

    // Each part of a partial type sees the other's members. The parameter
    // belongs to the part that declares it.
    partial class Split(int size) {
        //                  ^ def split-param
        public int Initial = size;
        //                   ^ jump split-param
        public int Get() => size;
        //                  ^ jump split-field
    }
    partial class Split {
        public int size = 1;
        //         ^ def split-field
    }

    class Base {
        protected int depth;
        //            ^ def base-depth
    }
    // Base chains are not followed, so a member body that could see an
    // inherited member lists it with the parameter.
    class Derived(int depth, int width) : Base {
        //            ^ def derived-param
        //                       ^ def width
        public int Get() => depth;
        //                  ^ list derived-param, base-depth
        public int Initial = depth;
        //                   ^ jump derived-param
    }
    class Sized(int width) : Derived(width, width) {
        //          ^ def sized-width
        //                           ^ jump sized-width
    }

    enum Mode { On }
    //   ^ def mode
    // A default value does not see the parameters.
    class Switch(Mode Mode = Mode.On) { public Mode Get() => Mode; }
    //                       ^ jump mode
    //                ^ def mode-param
    //                                                       ^ jump mode-param

    struct Point(int x) { public int X => x; }
    //               ^ def x
    //                                    ^ jump x

    // A positional parameter also declares the property of the same name.
    record Person(string First) { public string Greeting => First; }
    //                   ^ def first
    //                                                      ^ jump first
    readonly record struct Pair(int Left) { public int Twice => Left * 2; }
    //                              ^ def left
    //                                                          ^ jump left
}
