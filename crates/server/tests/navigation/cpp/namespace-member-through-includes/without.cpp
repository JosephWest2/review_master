// entry: cpp.def.namespace-members
// Without an include of align.h, the name here is the C library's
// ::max_align_t, which the index does not read.
#include <cstddef>
namespace n { max_align_t without; }
//            ^ list n-max
