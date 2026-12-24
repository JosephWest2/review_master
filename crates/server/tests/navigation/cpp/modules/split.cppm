// entry: cpp.hl.unmapped-extensions
export module B;
import A
;
export int run() { return A(); }
//                        ^ list function
