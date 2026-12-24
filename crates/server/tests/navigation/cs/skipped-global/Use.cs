// entry: all.def.skipped-file-marks-side-incomplete
using Other;
class Use { MyType field; Both item; }
//          ^ jump type; clear without Unrelated.cs
//                        ^ list first, second
