// entry: all.def.skipped-file-marks-side-incomplete
//
// The index skips more.h (its last line is too long). It spells `area`, so
// it may declare a second one: the only `geo::area` the index sees is not
// known to be the only one. It does not spell `perimeter`.
#include "shapes.h"
#include "more.h"
int a = geo::area();
//           ^ list area
int p = geo::perimeter();
//           ^ jump perimeter
