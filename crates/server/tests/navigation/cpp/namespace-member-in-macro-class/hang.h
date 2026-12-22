// entry: cpp.def.namespace-members
// With a macro between `class` and the name, the class is not read as a
// class, so its members are unknown and may include the name.
namespace base {
enum class ThreadType { kMain };
//         ^ def namespace-thread-type
class BASE_EXPORT HangWatcher {
 public:
  enum class ThreadType { kIO };
  void Register(ThreadType type);
};
}
