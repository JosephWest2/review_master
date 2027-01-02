// entry: cpp.def.namespace-members
// The path is from an include root: the one file it can name.
#include "n/max.h"
namespace n { max_align_t rooted; }
//            ^ jump n-max
