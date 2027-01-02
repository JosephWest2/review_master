// entry: c.def.typedef-struct-same-name
Point far;
// ^ list point, other-point
// Only types.h declares Value, but this file does not include it, so the list
// of best matches keeps both of its declarations.
Value w;
// ^ list value, value-alias
