// entry: cpp.def.namespace-members
namespace n {
  int helper();
//    ^ def nhelper
//    ^ list nhelper
  int count;
//    ^ def ncount
  struct Box {};
//       ^ def nbox
  int f() { return helper() + count; }
//                 ^ jump nhelper
//                            ^ jump ncount
  namespace inner { Box g() { return Box(); } }
//                  ^ jump nbox
//                                   ^ jump nbox
}
int h() { return n::helper() + n::count; }
//                  ^ jump nhelper
//                                ^ jump ncount
n::Box b;
// ^ jump nbox
int n::f2() { return helper(); }
//                   ^ jump nhelper
int u() { using namespace n; return helper(); }
//                                  ^ jump nhelper

// Not reached from here: no namespace, qualifier or directive names n.
int outside() { return helper(); }
//                     ^ list nhelper
namespace other {}
int k() { using namespace other; return helper(); }
//                                      ^ list nhelper
int r() { return other::helper(); }
//                       ^ list nhelper

// Two namespaces declaring the name.
namespace p1 { int twice(); }
//                 ^ def p1twice
namespace p2 { int twice(); int f() { return twice(); } }
//                 ^ def p2twice
//                                           ^ list p1twice, p2twice
namespace p1 { int g() { return twice(); } }
//                              ^ list p1twice, p2twice

// A call with arguments: argument-dependent lookup can choose a function
// from an argument's namespace, and argument types are not read.
namespace n { int take(int); int g(int v) { return take(v); } }
//                ^ def ntake
//                                                 ^ list ntake
int t() { return n::take(1); }
//                  ^ jump ntake

// A `using` declaration of the name may bring another declaration.
namespace n { int pick(); int g2() { using lib::pick; return pick(); } }
//                ^ def npick
//                                                           ^ list npick

// A longer qualifier names another namespace of that name.
int q() { return lib::n::helper(); }
//                       ^ list nhelper

// Inside n, a template named through another namespace.
namespace n {
  template <class> struct Tpl {};
//                        ^ def ntpl
  lib::Tpl<int> tv;
//     ^ list ntpl
}

// A forward declaration declares its name in the namespace around it.
namespace fw { struct Fc; }
//                    ^ jump fwfc
namespace fw { struct Fc {}; namespace detail { struct Fc; } }
//                    ^ def fwfc
//                                                     ^ list fwfc
namespace fw { struct Outer { struct Fd; }; struct Fd {}; }
//                                   ^ list fwfd
//                                                 ^ def fwfd
namespace fw { struct Fe {}; namespace detail { struct G { friend class Fe; }; } }
//                    ^ def fwfe
//                                                                       ^ list fwfe
namespace fw { struct H { friend class Fe; }; }
//                                     ^ jump fwfe

// What a project adds to std is not all of it.
namespace std { int extra(); }
//                  ^ def stdextra
int e() { return std::extra(); }
//                    ^ list stdextra

// A class member through its class.
struct Widget { static int make(); };
//                         ^ def wmake
int w() { return Widget::make(); }
//                       ^ jump wmake; known failure: gets list wmake
