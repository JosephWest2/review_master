namespace Shop {
  public class Sub : Base { public static void Show(double x) {} }
//                                             ^ def show
  public class Counter { public static int Total; }
//                                         ^ def total
}
