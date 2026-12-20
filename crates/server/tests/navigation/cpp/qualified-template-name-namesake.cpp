// entry: cpp.def.qualified-template-name-namesake
//
// `qn::T<int>` names the namespace's template, never a type of the same name
// outside the namespace, wherever the qualified name is used.
template <class X> concept C = true;
struct T {};
//     ^ def struct
namespace qn { template <class> struct T {}; }
//                                     ^ def qn-t
//                                     ^ jump qn-t; known failure: gets jump struct
template <C T> struct QT { qn::T<int> a; };
//                             ^ jump qn-t; known failure: gets jump struct
template <class T> struct QU { qn::T<int> a; };
//                                 ^ jump qn-t; known failure: gets jump struct
qn::T<int> x;
//  ^ jump qn-t; known failure: gets jump struct
void f() { qn::T<int> y; }
//             ^ jump qn-t; known failure: gets jump struct
