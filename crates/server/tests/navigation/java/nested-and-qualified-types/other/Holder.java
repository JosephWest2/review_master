package other;

// Namesakes, so that no type name below is unique in the snapshot.
public class Holder {
    //       ^ def holder
    public static class Inner {}
    //                  ^ def holder-inner
    public static class Deep {}
    //                  ^ def holder-deep
    public static class Entry {}
    //                  ^ def holder-entry
}

class Iso {}
//    ^ def other-iso
