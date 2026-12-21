// entry: java.def.generic-type-parameters
//
// `class Box<T>` declares a type parameter. Inside Box, T is that parameter,
// even when the package also has a class named T.
package app;

import java.util.List;

class Box<T extends Comparable<T>> {
    //    ^ def type-param
    //                         ^ jump type-param
    T value;
//  ^ jump type-param

    // A method's and a constructor's own parameters, and a wildcard bound.
    <U> U first(List<? extends U> items, T fallback) { return items.get(0); }
//   ^ def method-param
//      ^ jump method-param
//                             ^ jump method-param
//                                       ^ jump type-param
    <T> Box(T other) {}
//   ^ def constructor-param
//          ^ jump constructor-param

    // An inner class sees the outer parameter. A nested class can declare its own.
    class Inner { T inner; }
//                ^ jump type-param
    static class Nested<T> { T nested; }
    //                  ^ def nested-param
    //                       ^ jump nested-param
    // javac rejects the outer T in a static context, but T still names it.
    static class Static { T value; }
//                        ^ jump type-param
}

interface Source<T> { T get(); }
//               ^ def interface-param
//                    ^ jump interface-param

record Pair<T>(T first, T second) { T left() { return first; } }
//          ^ def record-param
//             ^ jump record-param
//                                  ^ jump record-param

// A declaration's own name is not a use of a parameter of that name.
class Self<Self> { Self self; <T> void T() {} }
//    ^ def self-class
//    ^ jump self-class
//         ^ def self-param
//                 ^ jump self-param
//                             ^ def t-param
//                                     ^ def t-method
//                                     ^ list t-method

// A call names a method, never a type parameter of that name.
class R { void V() {} <V> void g() { V(); } <U> U U() { return U(); } }
//             ^ def r-method
//                     ^ def r-param
//                                   ^ jump r-method
//                                           ^ def u-param
//                                              ^ jump u-param
//                                                ^ def u-method
//                                                             ^ jump u-method

// A record pattern names a local record.
class Patterns {
    int f(Object o) {
        record Pair(int a, int b) {}
//             ^ def pair
        if (o instanceof Pair(int a, int b)) return a;
//                       ^ jump pair
        return switch (o) { case Pair(var a, var b) -> a; default -> 0; };
//                               ^ jump pair
    }
}

// A bare read names a field, never a type parameter of that name.
class Fld<W> { int W; int f() { return W; } }
//        ^ def fld-param
//                 ^ def fld-field
//                                     ^ jump fld-field

// A generic method's parameters cover its annotations, as javac reads them.
class W {}
//    ^ def w-class
@interface Tag { Class<?> value(); }
class Ann { @Tag(W.class) <W> void h() {} }
//               ^ jump w-param
//                         ^ def w-param

// Control: outside Box, T is the class.
class Holder {
    T item;
//  ^ jump class
}
