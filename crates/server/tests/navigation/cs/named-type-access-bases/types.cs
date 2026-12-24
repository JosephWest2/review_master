// entry: cs.mem.named-type-access
//
// A call through a type's name may bind to an overload a base class declares.
// Where a class up the chain is not in the snapshot, or was read past a parse
// error, the call keeps the list. Fields, structs and interfaces do not.
using System.Threading.Tasks;

namespace Bases {
  class MyTask : Task {
    public static void Run(string s) {}
//                     ^ def trun
  }
  class Failure : System.Exception {
    public static void Print(string s) {}
//                     ^ def fprint
    public static int Count;
//                    ^ def fcount
  }
  class Middle : Task {}
  class Lower : Middle {
    public static void Start(string s) {}
//                     ^ def lrun
  }
  class Plain {}
  class Read : Plain, IOutside {
    public static void Go(string s) {}
//                     ^ def rrun
  }
  record Root(int X);
  record Kept(int X) : Root(X) {
    public static void Keep(string s) {}
//                     ^ def krun
  }
  record struct Pair(int X) : IOutside {
    public static void Join(string s) {}
//                     ^ def prun
  }
  class Outer {
    public class Inner : Task {
      public static void Wait(string s) {}
//                       ^ def irun
    }
  }
  class Loop1 : Loop2 {
    public static void Spin(string s) {}
//                     ^ def l1run
  }
  class Loop2 : Loop1 {}
  class OnDamaged : Damaged {
    public static void Mend(string s) {}
//                     ^ def drun
  }
}
