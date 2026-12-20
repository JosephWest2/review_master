// entry: cpp.def.global-hides-enclosing-scope
int x;
//  ^ def gx
int draw();
//  ^ def gdraw
int helper();
//  ^ def global
struct Widget { int x; void draw(); void run(); };
//                  ^ def mx
//                          ^ def mdraw
void Widget::run() { x = 3; draw(); }
//                   ^ jump mx
//                          ^ jump mdraw
namespace m {
  int helper();
//    ^ def mhelper
  int f2() { return helper(); }
//                  ^ jump mhelper
}
namespace detail { int helper(); struct Reader { int run(); }; }
//                     ^ def dhelper
int detail::Reader::run() { return helper(); }
//                                 ^ jump dhelper
struct Gadget { Gadget(); void run(); Gadget clone(); };
//     ^ def gadget
void Gadget::run() { Gadget g; Gadget(); }
//   ^ jump gadget
//                   ^ jump gadget
//                             ^ jump gadget
   Gadget::Gadget() {}
// ^ jump gadget
   Gadget Gadget::clone() { return Gadget(); }
// ^ jump gadget
//        ^ jump gadget
//                                 ^ jump gadget
#define EXPORT(name) name
//      ^ def export
struct Panel { int EXPORT(size); void run(); };
void Panel::run() { EXPORT(1); }
//                  ^ jump export
struct Pos { struct { int x; } pos; void run(); };
void Pos::run() { x = 1; }
//                ^ jump gx
namespace n1 { typedef struct { int x; } S; int f() { return x; } }
//                                                           ^ jump gx
struct Pal { friend int draw(Pal); void run(); };
void Pal::run() { draw(); }
//                ^ jump gdraw
struct Z {};
int adl(Z);
//  ^ def gadl
namespace o { int adl(); int g(Z z) { return adl(z); } }
//                                           ^ jump gadl
namespace later { int f() { return helper(); } int helper(); }
//                                 ^ jump global
namespace a1 { namespace inner { int helper(); } }
namespace b1 { namespace inner { int f() { return helper(); } } }
//                                                ^ jump global
struct Ref { int x; int& get(); };
//               ^ def refx
int& Ref::get() { return x; }
//                       ^ jump refx

namespace outer { int helper(); namespace sib {} int f() { return helper(); } }
//                    ^ def outer-helper
//                                                                ^ jump outer-helper
template <class T> struct Sp { int x; void run(); };
template <> struct Sp<int> { int y; void run(); };
void Sp<int>::run() { x = 1; }
//                    ^ jump gx
template <class T> struct K { int x; int run(); };
//                                ^ def kx
template <> int K<int>::run() { return x; }
//                                     ^ jump kx
template <class T> struct QA { template <class U> struct QB { int x; void f(); }; };
template <> template <> struct QA<int>::QB<char> { int y; void f(); };
void QA<int>::QB<char>::f() { x = 1; }
//                            ^ jump gx
namespace na::nb { int helper(); int f() { return helper(); } }
//                     ^ def nested-helper
//                                                ^ jump nested-helper
template <class T, class = void> struct E { int x; int run(); };
template <class T> struct E<T, std::enable_if_t<(sizeof(T) > 4)>> { int run(); };
template <class T> int E<T, std::enable_if_t<(sizeof(T) > 4)>>::run() { return x; }
//                                                                             ^ jump gx
struct Pm { int m; }; Pm *pm;
template <class T> struct D { int x; int run(); };
template <> struct D<decltype(pm->m)> { int run(); };
int D<int>::run() { return x; }
//                         ^ jump gx
template <class T> struct QC { struct QCB { int x; void f(); }; };
template <> struct QC<int>::QCB { int y; void f(); };
void QC<int>::QCB::f() { x = 1; }
//                       ^ jump gx
namespace qn { template <class T> struct QNA { template <class U> struct QNB { static int helper(); }; };
template <> template <> struct QNA<int>::QNB<char> { int run(); }; }
int qn::QNA<int>::QNB<char>::run() { return helper(); }
//                                          ^ jump global
