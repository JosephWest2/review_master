// entry: c.def.typedef-struct-same-name
//
// A typedef named after the struct, union or enum it defines names that
// same type, so the name jumps to the struct, where its members are.
typedef struct Point {
//             ^ def point
//             ^ jump point; known failure: gets list point, point-alias
    int x;
} Point;
//^ def point-alias
//^ jump point; known failure: gets list point, point-alias

typedef union Value { int i; float f; } Value;
//            ^ def value
//                                      ^ def value-alias
//                                      ^ jump value; known failure: gets list value, value-alias

typedef enum Shade { DARK } Shade;
//           ^ def shade
//                          ^ def shade-alias
//                          ^ jump shade; known failure: gets list shade, shade-alias

// The typedef can come before the struct's body.
typedef struct Node Node;
//                  ^ def node-alias
//                  ^ jump node; known failure: gets list node, node-alias
struct Node { Node *next; };
//     ^ def node
//            ^ jump node; known failure: gets list node, node-alias

// Control: a typedef of another name for a struct is its own declaration.
typedef struct Point Location;
//                   ^ def location
