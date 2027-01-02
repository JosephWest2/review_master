// entry: cpp.def.qualified-template-name-namesake
//
// `qn::T<int>` names the namespace's template, never a type of the same name
// outside the namespace, also where the namespace is opened again. The
// template's own name is its declaration.
template <class X> concept C = true;
struct T {};
//     ^ def struct
namespace qn { template <class> struct T; }
namespace qn { template <class> struct T {}; }
//                                     ^ def qn-t
//                                     ^ jump qn-t
template <C T> struct QT { qn::T<int> a; };
//                             ^ list struct, qn-t, outer-t
template <class T> struct QU { qn::T<int> a; };
//                                 ^ list struct, qn-t, outer-t
qn::T<int> x;
//  ^ list struct, qn-t, outer-t
void f() { qn::T<int> y; }
//             ^ list struct, qn-t, outer-t
struct Outer { struct T {}; };
//                    ^ def outer-t
//                    ^ jump outer-t

// Control: a declaration no outer name reaches keeps the list it had.
struct Pair { void set(int); void set(double); };
//                  ^ def set-int
//                                 ^ def set-double
//                  ^ list set-int, set-double
namespace qn { struct L {}; }
//                    ^ def qn-l
//                    ^ list qn-l

// Control: where no namespace declares a type of the name, a qualified name
// still finds the one declared outside, as a namespace opened by a macro
// leaves it. A type inside a class or a function in a namespace does not count.
template <class> struct G {};
//                      ^ def g
struct Clock { using G = int; };
namespace util { void G(); }
void g() { detail::G<int> z; }
//                 ^ jump g

// Control: a class's own template, named through the class, is kept.
namespace other { struct N {}; }
struct Box { template <class> struct N {}; void f() { Box::N<int> n; } };
//                                   ^ def box-n
//                                                         ^ jump box-n
