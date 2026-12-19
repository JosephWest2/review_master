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
