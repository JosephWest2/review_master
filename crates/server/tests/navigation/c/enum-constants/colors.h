// entry: c.def.enum-constants
//
// An enum constant belongs to the scope around its enum, not to the enum's
// body, so a use jumps to it: in the same file, and through an included header.
enum Color { RED, GREEN = 2 };
//           ^ def red
//                ^ def green

enum { MAX_ITEMS = 8 };
//     ^ def max-items
