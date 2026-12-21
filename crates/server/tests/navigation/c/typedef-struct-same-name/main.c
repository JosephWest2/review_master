// entry: c.def.typedef-struct-same-name
#include "types.h"

Point origin;
// ^ jump point; known failure: gets list point, point-alias
struct Point corner;
//     ^ jump point; known failure: gets list point, point-alias
Value v;
// ^ jump value; known failure: gets list value, value-alias
Shade s;
// ^ jump shade; known failure: gets list shade, shade-alias
Node *head;
// ^ jump node; known failure: gets list node, node-alias
Location here;
//  ^ jump location
