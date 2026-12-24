// entry: cs.mem.named-type-access
//
// A skipped part of the enclosing class may add a base outside the snapshot,
// whose property hides the type.
namespace Shop {
  public class Member { public int Claims; }
//                                 ^ def claims
  public class Notice { public int Claims; }
//                                 ^ def nclaims
  public partial class Page {
    int Run() => Member.Claims;
//                      ^ list claims, nclaims
  }
}
