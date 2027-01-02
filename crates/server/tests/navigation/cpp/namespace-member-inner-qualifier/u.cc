// entry: cpp.def.namespace-members
// `b` in `a::b::c` is qualified by `a`: a class first, then the namespace.
#include "m.h"
namespace base::android {
auto a = Manager::Reason::kA;
//                ^ list reason
}
namespace base {
auto b = android::Reason::kA;
//                ^ jump reason
}
namespace base::chrono {
auto c = std::chrono::steady_clock::now();
//                    ^ list base-clock
}
