// entry: all.def.skipped-file-marks-side-incomplete
using static Constants;
class Use { int Read() => Size; }
//                        ^ jump size; marked without More.cs
