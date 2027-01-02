// entry: c.def.enum-constants
//
// Two included headers each declare a RED: a list.
#include "colors.h"
#include "palette.h"

int both(void) { return RED; }
//                      ^ list red, palette-red
