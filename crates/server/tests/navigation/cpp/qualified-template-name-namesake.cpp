// entry: cpp.def.qualified-template-name-namesake
//
// Inside a template, `qn::T<int>` names the namespace's template, never a type
// of the same name outside it.
template <class X> concept C = true;
struct T {};
//     ^ def struct
namespace qn { template <class> struct T {}; }
//                                     ^ def qn-t
template <C T> struct QT { qn::T<int> a; };
//                             ^ jump qn-t; known failure: gets jump struct
template <class T> struct QU { qn::T<int> a; };
//                                 ^ jump qn-t; known failure: gets jump struct
