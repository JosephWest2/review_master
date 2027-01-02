// entry: c.def.typedef-struct-same-name
//
// Two files declare a Point and this file includes neither: still a list.
typedef struct Point { int y; } Point;
//             ^ def other-point
//                              ^ def other-point-alias

int area(void);
