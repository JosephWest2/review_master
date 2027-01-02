// entry: c.def.enum-constants
//
// The macro in an included header replaces the enum constant of its name.
#include "ready.h"

int ready(void) { return READY; }
//                       ^ jump ready-macro
