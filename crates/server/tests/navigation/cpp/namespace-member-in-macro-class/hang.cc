// entry: cpp.def.namespace-members
#include "hang.h"
// The out-of-line body looks in HangWatcher first.
namespace base {
void HangWatcher::Register(ThreadType type) {}
//                         ^ list namespace-thread-type
ThreadType Main() { return ThreadType::kMain; }
// ^ jump namespace-thread-type
}
