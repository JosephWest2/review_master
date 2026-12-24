// entry: cpp.def.namespace-members
// Behind an export macro the class is misread, and its deleted copy
// constructor would otherwise look like the only Thread in the namespace.
// A class named in the misread item has no second declaration.
namespace base {
class PlatformThread {
//    ^ def platform-thread
 public:
  class Delegate {};
};
class BASE_EXPORT Thread : PlatformThread::Delegate {
 public:
  bool IsValid() const { return !moved_from; }
  Thread(const Thread&) = delete;
//^ def thread-copy
  void Stop();
};
}
