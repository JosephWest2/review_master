// entry: all.def.skipped-file-marks-side-incomplete
#include "bridge.h"
int read(Item item) { return item.value; }
//                                ^ list field; marked without bridge.h
