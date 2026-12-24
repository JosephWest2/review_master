// entry: cs.mem.named-type-access
//
// A value bound in any of C#'s other forms hides the type too.
using System;
using System.Linq;
using Shop;

namespace Shop.Values {
  class Binder {
    Func<Gadget, int> Lambda = Widget => Widget.Size;
//                                              ^ list gsize, wsize
    Func<Gadget, int> Lambda2 = (Gadget Widget) => Widget.Size;
//                                                        ^ list gsize, wsize
    int Out() { Make(out var Widget); return Widget.Size; }
//                                                  ^ list gsize, wsize
    int Each(Gadget[] all) { foreach (var Widget in all) return Widget.Size; return 0; }
//                                                                     ^ list gsize, wsize
    int Pattern(object o) => o is Gadget Widget ? Widget.Size : 0;
//                                                       ^ list gsize, wsize
    int Switch(object o) => o switch { Gadget Widget => Widget.Size, _ => 0 };
//                                                             ^ list gsize, wsize
    int Catch() { try { return 0; } catch (GadgetError Widget) { return Widget.Size; } }
//                                                                             ^ list gsize, wsize
    int Query(Gadget[] all) => (from Widget in all select Widget.Size).First();
//                                                               ^ list gsize, wsize
    int Tuple() { var (Widget, n) = (new Gadget(), 1); return Widget.Size; }
//                                                                   ^ list gsize, wsize
    int Using() { using var Widget = new Gadget(); return Widget.Size; }
//                                                               ^ list gsize, wsize
    int For() { for (var Widget = new Gadget(); ; ) return Widget.Size; }
//                                                                ^ list gsize, wsize
    int Local() { int Inner(Gadget Widget) => Widget.Size; return Inner(null); }
//                                                   ^ list gsize, wsize
    void Make(out Gadget g) { g = null; }
  }
}
