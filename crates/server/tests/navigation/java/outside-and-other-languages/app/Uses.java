// entry: java.imp.single-type-import-precedence
//
// A type in a package that a file of the snapshot declares is never
// outside, whether a Kotlin, Groovy or Scala file declares it, or a Java
// file whose package line has a comment or a line break, or the index does
// not read it, as with an annotation type. Only a package no file declares
// is outside.
package app;

import greet.kotlin.Greeter;
import greet.kotlin.Wave;
import odd.lines.Thing;
import odd.commented.Commented;
import odd.lines.Missing;
import lib.Fmt;
import bom.kt.Bom;
import one.line.Licence;
import gvy.lines.Lines;
import fun.util.Tick;
import sc.chained.Chained;
import next.line.Next;
import org.junit.Test;
import greet.elsewhere.Far;
import next.elsewhere.Gone;

class Uses {
    Greeter g;
    // ^ nothing; known failure: gets list other-greeter
    Wave w;
    // ^ nothing
    Wave.Builder b;
    // ^ nothing
    //   ^ nothing
    Thing t;
    // ^ list thing
    Commented c;
    // ^ list commented
    Missing m;
    // ^ nothing
    Fmt.Style s;
  //^ nothing
    //  ^ list fmt-style
    Bom bom;
  //^ nothing
    Licence licence;
    // ^ nothing
    Lines lines;
    // ^ nothing
    Tick tick;
    // ^ nothing
    Chained chained;
    // ^ nothing
    Next next;
    // ^ nothing
    Test test;
    // ^ outside
    Far far;
  //^ outside
    Gone gone;
    // ^ outside
}
