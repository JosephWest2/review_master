// entry: c.def.prototype-and-definition-listed
//
// A prototype and a definition are one function when their parameter types
// agree. Parameter names do not count, and `()` is `(void)`.
int area(int, const char *[]);
//  ^ jump area-body
int area(int w, const char *names[]) { return w + (names != 0); }
//  ^ def area-body

int zero();
//  ^ jump zero-body
int zero(void) { return 0; }
//  ^ def zero-body

// Control: an old-style definition names its parameters without their types,
// and `()` beside a list of parameters says nothing about them. Neither is
// compared with a typed list, so each stays a list.
int old(int a);
//  ^ def old-proto
int old(a) int a; { return a; }
//  ^ def old-body

int loose();
//  ^ def loose-proto
int loose(int x) { return x; }
//  ^ def loose-body

int run(void) { return area(1, 0) + zero() + old(1) + loose(2); }
//                     ^ jump area-body
//                                  ^ jump zero-body
//                                           ^ list old-proto, old-body
//                                                    ^ list loose-proto, loose-body
