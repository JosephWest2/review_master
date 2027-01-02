// entry: cs.mem.named-type-access
using Shop;
using Other;

class Both {
  void Run() => Widget.Make();
//                     ^ list wmake, wmake2, omake, gmake
}
