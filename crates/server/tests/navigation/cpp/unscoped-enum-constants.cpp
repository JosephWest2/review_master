// entry: cpp.def.unscoped-enum-constants
//
// In C++ an unscoped enum's constant also belongs to the scope around the
// enum, but its use still gives a list.
enum Mode { FAST, SLOW };
//          ^ def fast

int speed(Mode m) { return m == FAST; }
//                              ^ jump fast; known failure: gets list fast
