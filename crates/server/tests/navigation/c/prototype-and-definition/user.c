// entry: c.def.prototype-and-definition-listed
//
// Control: a file that includes only the header jumps to the prototype, the
// one declaration it can see.
#include "shared.h"

int user(void) { return shared(); }
//                      ^ jump shared-proto
