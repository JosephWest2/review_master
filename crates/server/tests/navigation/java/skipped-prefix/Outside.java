// entry: all.def.skipped-file-marks-side-incomplete
import static vendor.Foreign.go;
class Outside extends api.Middle { void call() { go(); } }
//                                               ^ outside; marked without Extra.java
