// entry: cs.mem.named-type-access
//
// A skipped file that names the type, or a class it derives from, may hold
// another overload, however the use spells the type.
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
      Counter.Total = 1;
//            ^ jump total
    }
  }
}
