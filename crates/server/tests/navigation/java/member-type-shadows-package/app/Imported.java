// entry: java.imp.nested-and-qualified-types
package app;

import other.C;

class Imported {
    static class C {}
    //           ^ def imported-member-c

    C member;
  //^ jump imported-member-c
}
