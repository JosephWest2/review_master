// entry: c.def.prototype-and-definition-listed
//
// A prototype and the definition in the same file declare one function, so
// a call jumps to the definition. So does the prototype's own name.
int helper(void);
//  ^ def proto
//  ^ jump body; known failure: gets list proto, body

static int twice(int n);
//         ^ jump twice; known failure: gets list twice, twice-proto
//         ^ def twice-proto

int main(void) { return helper() + twice(2); }
//                      ^ jump body; known failure: gets list proto, body
//                                 ^ jump twice; known failure: gets list twice, twice-proto

int helper(void) { return 1; }
//  ^ def body
//  ^ jump body; known failure: gets list proto, body

static int twice(int n) { return n * 2; }
//         ^ def twice
//         ^ jump twice; known failure: gets list twice, twice-proto

// Control: a definition in each #ifdef branch is still a list.
int pick(void);
//  ^ def pick-proto
#ifdef FAST
int pick(void) { return 1; }
//  ^ def pick-fast
#else
int pick(void) { return 2; }
//  ^ def pick-slow
#endif

int choose(void) { return pick(); }
//                        ^ list pick-fast, pick-slow
