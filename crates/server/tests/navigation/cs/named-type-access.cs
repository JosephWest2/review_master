// entry: cs.mem.named-type-access
class Widget { public static Widget Make() => null; }
//                                  ^ def wmake
class Gadget { public static Gadget Make() => null; }
//                                  ^ def gmake
enum Color { Red, Green }
//           ^ def red
enum Light { Red, Amber }
//           ^ def lred
class Use {
  void Run() {
    Widget.Make();
//         ^ jump wmake
    var c = Color.Red;
//                ^ jump red
  }
}
