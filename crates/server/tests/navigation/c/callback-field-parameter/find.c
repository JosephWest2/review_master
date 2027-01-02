// entry: c.def.callback-parameters-in-c
//
// ops.h is not included, and key is declared nowhere a use can reach.
int find(void) { return key; }
//                      ^ nothing
