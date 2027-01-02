// entry: java.imp.single-type-import-precedence
//
// A Kotlin, Groovy or Scala file whose package cannot be read can declare
// any package, so no import is outside.
package app;

import org.junit.Test;

class Uses {
    Test test;
    // ^ nothing
}
