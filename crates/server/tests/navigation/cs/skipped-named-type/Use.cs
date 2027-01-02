// entry: cs.mem.named-type-access
//
// A skipped file that names the type, or a class it derives from, may hold
// another overload, however the use spells the type. One that spells only a
// namespace this file imports cannot change the answer.
using Faraway.Things;
using Lib;
using V = Shop.Counter;
using W = Shop.Widget;

namespace Shop {
  class Use {
    void Run() {
      Widget.Print(3);
//           ^ list print, print2; marked without WidgetMore.cs
      W.Print(3);
//      ^ list print, print2; marked without WidgetMore.cs
      Sub.Show(3);
//        ^ list show, bshow; marked without BaseMore.cs
      V.Total = 1;
//      ^ jump vtotal; marked without Near.cs
      Dial.Mark = 1;
//         ^ jump mark; clear without Unrelated.cs
    }
  }
}
