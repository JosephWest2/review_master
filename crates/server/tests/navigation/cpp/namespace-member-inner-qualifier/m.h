// entry: cpp.def.namespace-members
// Chromium's SelfCompactionManager has this shape: the class is misread, so
// its alias is not recorded and the enum looks like the only Reason.
namespace base::android {
enum class Reason { kA };
//         ^ def reason
class BASE_EXPORT Manager {
 public:
  using Reason = Reason;
};
}
namespace base::chrono {
struct steady_clock {};
//     ^ def base-clock
}
