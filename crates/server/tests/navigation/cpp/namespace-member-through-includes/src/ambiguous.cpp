// entry: cpp.def.namespace-members
// Two files can be n/dup.h, so neither is known to be included.
#include "n/dup.h"
namespace n { max_align_t ambiguous; }
//            ^ list n-max
