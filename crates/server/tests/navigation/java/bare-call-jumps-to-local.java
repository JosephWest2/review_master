// entry: java.def.bare-call-jumps-to-local
//
// In Java, methods and variables live in separate namespaces. `size()` calls
// the method even where a local variable named size is in scope.
class Basket {
    int size() { return 3; }
    //  ^ def method

    int total() {
        int size = 2;
        //  ^ def local
        return size() + size;
        //     ^ jump method
        //              ^ jump local
    }

    // Control: the same call with no local of that name.
    int count() {
        int n = 2;
        return size() + n;
        //     ^ jump method
    }
}

// A field and a method of the same name, as in Guava's GeneralRange
// (`hasUpperBound` and `hasUpperBound()`): a call names the method.
class Range {
    private final boolean bounded = true;
    //                    ^ def field
    boolean bounded() { return bounded; }
    //      ^ def bounded-method

    boolean check() {
        return bounded() && this.bounded();
        //     ^ jump bounded-method
        //                       ^ jump bounded-method
    }
}

// A call through another object may name a method generated from a field,
// as Lombok's @Builder does in Halo's ContentWrapper
// (`ContentWrapper.builder().snapshotName(...)`). No method is declared, so
// the field stays a candidate.
class Wrapper {
    private String snapshotName;
    //             ^ def snapshot-field

    static Object build() {
        return Wrapper.builder().snapshotName("draft");
        //                       ^ list snapshot-field
    }
}
