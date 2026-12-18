// entry: cs.def.partial-types
//
// A partial class is one type split across files. A member declared in
// several parts gives a list of every part. A member declared in one part
// jumps.
partial class Panel {
    void Paint(double x) {}
    //   ^ def paint-double
    void Fit() {}
    //   ^ def fit

    void Run() {
        this.Paint(3);
        //   ^ list paint-double, paint-int
        Fit();
        //^ jump fit
    }
}
