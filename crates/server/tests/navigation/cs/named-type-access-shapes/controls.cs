// entry: cs.mem.named-type-access
//
// Where the qualifier may be a value, or the type or member is not known for
// sure, the answer stays the ranked list.
using Shop;

namespace Shop.Back {
  class Holder {
    Gadget Widget { get; }
//         ^ def holder-widget
    Color Color { get; }
    int Read() => Widget.Size;
//                       ^ list gsize, wsize
    object Paint() => Color.Red;
//                          ^ list red
    int Local() { var Widget = new Gadget(); return Widget.Size; }
//                                                         ^ list wsize, gsize
  }
  class Other2 {
    int Param(Gadget Widget) => Widget.Size;
//                                     ^ list gsize, wsize
    void Generic<Widget>() => Widget.Make();
//                                   ^ list wmake, wmake2, gmake, omake
    void Inherited() => Special.Make();
//                              ^ list wmake, wmake2, gmake, omake
    int Twins() => Flag.On;
//                      ^ list on1, on2
    object Space() => Shop.Widget;
//                         ^ list holder-widget, shop-widget, other-widget
  }
}
namespace Shop.Side {
  class Clerk {
    void Run() => Ticket.Print();
//                       ^ list print, rprint
  }
}
namespace Shop {
  partial class Counter {
    int Read() => Widget.Size;
//                       ^ list gsize, wsize
    void Deep() => Widget.Part.Spare();
//                             ^ list wspare, gspare
  }
  class Kid : Base {
    int Read() => Widget.Size;
//                       ^ list gsize, wsize
    void Again() => Remake.Make();
//                         ^ list rmake, wmake, wmake2, gmake
  }
}
