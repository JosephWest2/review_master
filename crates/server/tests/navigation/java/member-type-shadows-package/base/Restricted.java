package base;

public class Restricted {
    static class C {}
    protected static class Protected {}
    //                     ^ def protected
    public interface Contract {
        class Nested {}
        //    ^ def nested
    }
}
