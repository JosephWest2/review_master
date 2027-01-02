// entry: cpp.def.namespace-members
#include "thread.h"
namespace base {
void Thread::Stop() {}
//    ^ list thread-copy
PlatformThread::Delegate* delegate;
// ^ jump platform-thread
}
