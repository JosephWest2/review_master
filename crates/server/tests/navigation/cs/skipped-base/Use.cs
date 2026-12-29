// entry: all.def.skipped-file-marks-side-incomplete
using static Constants;
partial class Child {
    public void Run(string value) {}
//              ^ def local
    int Read() { return Size; }
//                      ^ list field, constant
    void Test() { Run(1); }
//                ^ list local, inherited
}
