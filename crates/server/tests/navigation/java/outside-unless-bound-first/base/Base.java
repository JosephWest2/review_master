package base;

public class Base {
    protected static void assertThat(Object o) {}
    //                    ^ def base-assert
    public static class Entry {}
    //                  ^ def base-entry
    protected int Logger = 1;
    //            ^ def base-logger
    public static class Log { public static class Inner {} static void make() {} }
    //                  ^ def base-log
}
