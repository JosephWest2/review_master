// entry: cs.mem.named-type-access
//
// A member reached through its type's name: through a using directive, an
// enclosing namespace or an alias, nested, on another part of a partial type,
// or chosen by the type's arity. Overloads on the type give a list of them.
using Shop;
using W = Shop.Widget;

namespace Shop.Front {
  class Use {
    void Run() {
      Widget.Count = 1;
//           ^ jump wcount
      W.Count = 2;
//      ^ jump wcount
      Shop.Widget.Count = 3;
//                ^ jump wcount
      Widget.Part.Spare();
//                ^ jump wspare
      Order.Close();
//          ^ jump close
      var c = Color.Red;
//                  ^ jump red
      Widget.Make(1);
//           ^ list wmake, wmake2
      Result.Ok();
//           ^ jump ok
      var n = nameof(Widget.Size);
//                          ^ jump wsize
      switch (c) { case Color.Red: break; }
//                            ^ jump red
    }
  }
}
