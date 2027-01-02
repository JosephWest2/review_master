// entry: cpp.def.qualified-template-name-outside
//
// Forms where a namespace's template still answers as a type of its name
// outside the namespace (#482).
struct T {};
//     ^ def struct

// A forward declaration is not a declaration to the index, so its own name
// reaches the struct.
namespace qn { template <class> struct T; }
//                                     ^ def qn-t-forward
//                                     ^ jump qn-t-forward; known failure: gets jump struct

// A template in an anonymous namespace inside `an` has no owner.
namespace an { namespace { template <class> struct T {}; } }
//                                                 ^ def an-t
void f() { an::T<int> y; }
//             ^ jump an-t; known failure: gets jump struct
