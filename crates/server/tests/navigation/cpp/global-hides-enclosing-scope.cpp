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
