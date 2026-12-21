namespace Shop {
  public class Widget {
//             ^ def shop-widget
    public static Widget Make() => null;
//                       ^ def wmake
    public static Widget Make(int size) => null;
//                       ^ def wmake2
    public int Size;
//             ^ def wsize
    public static int Count;
//                    ^ def wcount
    public class Part { public static Part Spare() => null; }
//                                         ^ def wspare
  }
  public class Gadget {
    public static Gadget Make() => null;
//                       ^ def gmake
    public int Size;
//             ^ def gsize
    public static int Count;
//                    ^ def gcount
    public class Part { public static Part Spare() => null; }
//                                         ^ def gspare
  }
  public partial class Order { public static Order Open() => null; }
//                                                 ^ def open
  public enum Color { Red, Green }
//                    ^ def red
  public class Special : Widget { }
  public class Result { public static Result Ok() => null; }
//                                           ^ def ok
  public class Result<T> { public static Result<T> Ok() => null; }
//                                                 ^ def tok
#if LEGACY
  public class Flag { public static int On; }
//                                      ^ def on1
#else
  public class Flag { public static int On; }
//                                      ^ def on2
#endif
}
namespace Other {
  public class Widget { public static Widget Make() => null; }
//             ^ def other-widget
//                                           ^ def omake
}
namespace Shop {
  public partial class Counter { Gadget Widget { get; } }
  public class Base { protected Gadget Widget { get; } }
  public class Remake : Widget { public static new Remake Make() => null; }
//                                                        ^ def rmake
}
