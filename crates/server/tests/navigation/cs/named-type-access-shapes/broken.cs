// entry: cs.mem.named-type-access
using Shop;

class Broken {
  void Run() { Widget.Count = ; }
//                    ^ list wcount, gcount
}
