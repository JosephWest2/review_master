// entry: cpp.def.overloads-and-specializations-listed
//
// In C++ a prototype and a definition in the same file can be two overloads,
// so a call stays a list.
int scale(int value);
//  ^ def scale-int
double scale(double value) { return value * 2; }
//     ^ def scale-double

int run() { return scale(1); }
//                 ^ list scale-int, scale-double

// So does a struct named the same as its typedef.
typedef struct Pair { int a; } Pair;
//             ^ def pair-tag
//                             ^ def pair-alias
Pair p;
// ^ list pair-tag, pair-alias
