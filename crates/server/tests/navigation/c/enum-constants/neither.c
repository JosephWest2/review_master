// entry: c.def.enum-constants
//
// Two files declare a RED and this file includes neither: a list.
int neither(void) { return RED; }
//                         ^ list red, palette-red

// A list of best matches keeps an enum constant beside a macro of its name.
int status(void) { return STATUS_OK; }
//                        ^ list status-enum, status-macro

// A constant of an enum inside a function is that function's alone.
int step(void) { return STEP; }
//                      ^ nothing
