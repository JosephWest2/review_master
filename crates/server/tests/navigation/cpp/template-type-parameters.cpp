// entry: cpp.def.template-type-parameters
//
// `template<class T>` declares a type parameter. Inside the template, T is
// that parameter, even when the file also declares a struct named T.
struct T {};
//     ^ def struct

template<class T> T max(T a, T b) {
//             ^ def type-param
//                ^ jump type-param
//                      ^ jump type-param
    return a < b ? b : a;
}

// A class template's parameter, beside a non-type parameter, in a member
// defined in the class and in one defined outside it.
template<typename T, int N> struct Array {
//                ^ def array-param
    T get(int i) const { T x = data[i]; return x; }
//  ^ jump array-param
//                       ^ jump array-param
    T data[N];
    void clear();
};
template<typename T, int N> void Array<T, N>::clear() { T empty{}; }
//                ^ def clear-param
//                                     ^ jump clear-param
//                                                      ^ jump clear-param

// A template template parameter, a default naming an earlier parameter and a
// requires clause.
template<template<class> class C, class D, class T = D> requires (sizeof(T) > 1)
//                             ^ def template-param
//                                      ^ def default-source
//                                               ^ def defaulted-param
//                                                   ^ jump default-source
//                                                                       ^ jump defaulted-param
struct Wrap { C<T> inner; };
//            ^ jump template-param
//              ^ jump defaulted-param

// A parameter pack.
template<class... Ts> void each(Ts... items) {}
//                ^ def pack-param
//                              ^ jump pack-param

// A member template defined outside its class template sees both lists.
template<class T> struct Outer { template<class U> U to(T t); };
template<class T> template<class U> U Outer<T>::to(T t) { return U(); }
//             ^ def outer-param
//                               ^ def member-param
//                                  ^ jump member-param
//                                          ^ jump outer-param
//                                                 ^ jump outer-param
//                                                               ^ jump member-param

// Control: outside the template, T is the struct, also in a specialisation.
struct Holder { T item; };
//              ^ jump struct
template<> struct Outer<int> { T item; };
//                             ^ jump struct
