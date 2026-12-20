// entry: cpp.def.constrained-template-parameters
//
// The grammar reads a constrained type parameter (`template <C T>`) as a value
// parameter, so a use of T as a type still jumps to a struct T outside.
struct T {};
//     ^ def struct
template <class X> concept C = true;

template <C T> void f(T t) {}
//          ^ def param
//                    ^ jump param; known failure: gets jump struct
