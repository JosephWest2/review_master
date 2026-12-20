// entry: cs.def.primary-constructor-parameter
//
// Names that are never a primary-constructor parameter, beside one of the
// same name: a qualifier that is the parameter's type, a setter's value, an
// operator's, conversion's, indexer's or delegate's own parameter, an
// attribute name and a tuple element's name. Those parameters are not
// declarations yet (cs.def.undeclared-member-kinds).
namespace N {
    enum Kind { On }
    //   ^ def kind
    class IdAttribute : System.Attribute { public IdAttribute(int n) {} }
    //    ^ def id-attribute

    record Item(Kind Kind, int value, int Id, int x) {
        //           ^ def kind-param
        //                     ^ def value-param
        //                                ^ def id-param
        //                                        ^ def x-param
        public Kind Get() => Kind.On;
        //                   ^ jump kind
        public string Text() => Kind.ToString();
        //                      ^ jump kind-param; known failure: gets jump kind
        public Kind Same() => Kind;
        //                    ^ jump kind-param
        public int Initial = value;
        //                   ^ jump value-param

        int stored;
        public int P { get => stored; set => stored = value; }
        //                                            ^ nothing
        public int Q { set { stored = value; } }
        //                            ^ nothing
        public int this[int x] { set { stored = x + value; } }
        //                  ^ def indexer-x
        //                  ^ jump indexer-x; known failure: gets nothing
        //                                      ^ jump indexer-x; known failure: gets nothing
        //                                          ^ nothing
        public event System.Action E { add { Use(value); } remove { } }
        //                                       ^ nothing
        static void Use(System.Action a) {}

        public static Item operator +(Item a, int x) => a with { Id = x };
        //                                        ^ def operator-x
        //                                        ^ jump operator-x; known failure: gets nothing
        //                                                            ^ jump operator-x; known failure: gets nothing
        public static implicit operator int(Item x) => x.Id;
        //                                       ^ def conversion-x
        //                                       ^ jump conversion-x; known failure: gets nothing
        //                                             ^ jump conversion-x; known failure: gets nothing
        delegate void Handler(int x);
        //                        ^ def delegate-x
        //                        ^ jump delegate-x; known failure: gets nothing

        [Id(50)] int tagged;
        //^ jump id-attribute; known failure: gets nothing
        public (int x, int y) Pair() => (x, 1);
        //          ^ def element-x
        //          ^ jump element-x; known failure: gets nothing
        //                               ^ jump x-param
    }
}
