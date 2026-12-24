// entry: all.def.skipped-file-marks-side-incomplete
//
// The index skips Skipped.java (its last line is too long) and skipped.py.
// Skipped.java spells Helper, so it could declare it: a use of Helper is a
// list. It does not spell Widget, so Widget still jumps. skipped.py spells
// Widget, but a Python file cannot declare a Java name.
package shop;

class Use {
    final Widget widget = null;
    //    ^ jump widget
    final Helper helper = null;
    //    ^ list helper
}
