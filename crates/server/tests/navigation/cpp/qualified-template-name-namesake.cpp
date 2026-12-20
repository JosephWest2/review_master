// entry: cpp.def.qualified-template-name-namesake
//
// `qn::T<int>` names the namespace's template, never a type of the same name
// outside the namespace, wherever the qualified name is used. The template's
// own name is its declaration.
template <class X> concept C = true;
struct T {};
//     ^ def struct
namespace qn { template <class> struct T {}; int v; }
//                                     ^ def qn-t
//                                     ^ jump qn-t
//                                               ^ def qn-v
//                                               ^ jump qn-v
template <C T> struct QT { qn::T<int> a; };
//                             ^ list struct, qn-t
template <class T> struct QU { qn::T<int> a; };
//                                 ^ list struct, qn-t
qn::T<int> x;
//  ^ list struct, qn-t
void f() { qn::T<int> y; }
//             ^ list struct, qn-t
int v;
struct Outer { struct T {}; };
//                    ^ def outer-t
//                    ^ jump outer-t

// Control: where no namespace declares a type of the name, a qualified name
// still finds the one declared outside, as a namespace opened by a macro
// leaves it. A type inside a class does not count.
template <class> struct G {};
//                      ^ def g
struct Clock { using G = int; };
void g() { detail::G<int> z; }
//                 ^ jump g
