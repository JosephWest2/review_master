// entry: c.def.prototype-and-definition-listed
//
// A prototype and a definition in two different headers: two files declare
// the name, so a use stays a list.
#include "proto.h"
#include "impl.h"

int main(void) { return work(); }
//                      ^ list work-proto, work-body
