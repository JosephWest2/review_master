// entry: cpp.hl.unmapped-extensions
export module B;
//     ^ nothing
import A;
export int run() { return A(); }
//                        ^ list function
