package util;

public class Strings {
    public static String trim(String s) { return s; }
    //                   ^ def trim
    public static final int LIMIT = 8;
    //                      ^ def limit
    public static int pad(int n) { return n; }
    //                ^ def pad-int
    public static int pad(long n) { return 0; }
    //                ^ def pad-long

    public static String quote(String s) { return s; }
    //                   ^ def quote

    public static class Builder {
    //                  ^ def builder
        public static Builder create() { return null; }
        //                    ^ def create
    }
}
