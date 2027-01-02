package shapes;

public class Outer {
    //       ^ def outer
    public static class Inner {
        //              ^ def inner
        public static class Deep {}
        //                  ^ def deep
    }
}
