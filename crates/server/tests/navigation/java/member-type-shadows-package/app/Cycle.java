// entry: java.imp.nested-and-qualified-types
//
// A cycle javac rejects still gets an answer.
package app;

class Cycle extends Cycle.T {
    static class T extends Cycle {
        C c;
      //^ jump top-c
    }
}

// A member type of the same name makes looking up `Cycle` walk the cycle.
class Ring {
    static class Cycle {}
}
