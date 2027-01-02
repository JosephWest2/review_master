// entry: all.def.skipped-file-marks-side-incomplete
import static tools.Util.helper;
class Use extends api.Middle { void call() { helper(); } }
//                                           ^ jump imported; marked without Extra.java
//                    ^ jump middle; marked without Extra.java
