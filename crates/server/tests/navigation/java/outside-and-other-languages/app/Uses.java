// entry: java.imp.single-type-import-precedence
//
// A Java file can import a class that a Kotlin, Groovy or Scala file
// declares, or one whose package line is written across lines or with a
// comment. Neither import is outside.
package app;

import greet.kotlin.Greeter;
import greet.kotlin.Wave;
import odd.lines.Thing;
import odd.commented.Commented;
import odd.lines.Missing;
import org.junit.Test;

class Uses {
    Greeter g;
    // ^ nothing; known failure: gets list other-greeter
    Wave.Builder w;
    //   ^ nothing
    Thing t;
    // ^ list thing
    Commented c;
    // ^ list commented
    Missing m;
    // ^ outside
    Test t;
    // ^ outside
}
