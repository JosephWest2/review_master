// entry: cpp.def.namespace-members
// The call means the range overload, which the index does not see.
#include "k.h"
#include <vector>
double f(std::vector<double>& v) { return folly::ksum(v); }
//                                               ^ list ksum-iterators
double g() { return folly::zero(); }
//                         ^ jump zero
