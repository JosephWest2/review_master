// entry: c.def.designated-initializer-field
//
// `.x = 1` names the field x of struct P. The reader gets a list that holds
// the field and the variable x, not a jump to either.
struct P { int x; int y; };
//             ^ def field

int x = 0;
//  ^ def variable

struct P p = { .x = 1, .y = x };
//              ^ list field, variable
//                          ^ jump variable
