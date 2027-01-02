// entry: c.def.typedef-other-tag-same-name
#include "types.h"

Shape triangle;
// ^ jump shape-alias; known failure: gets list shape-alias, shape
struct Shape square;
//     ^ jump shape; known failure: gets list shape-alias, shape
Handle h;
// ^ jump handle-pointer; known failure: gets list handle-pointer, handle
