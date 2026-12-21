package other;

// Members named like the imported ones and like java.lang.Math.abs, so that
// no name below is unique in the snapshot.
public class Namesakes {
    String trim(String s) { return s; }
    //     ^ def other-trim
    int LIMIT = 1;
    //  ^ def other-limit
    int pad(int n) { return n; }
    //  ^ def other-pad
    String join() { return ""; }
    //     ^ def other-join
    int abs(int n) { return n; }
    //  ^ def other-abs
    static class Builder {
    //           ^ def other-builder
        static Builder create() { return null; }
    }
}
