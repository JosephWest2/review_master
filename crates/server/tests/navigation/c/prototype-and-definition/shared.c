// entry: c.def.prototype-and-definition-listed
//
// Control: the prototype in an included header and the definition here.
#include "shared.h"

int shared(void) { return 3; }
//  ^ def shared-body
//  ^ jump shared-body

int again(void) { return shared(); }
//                       ^ jump shared-body
