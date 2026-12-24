// entry: cpp.hl.unmapped-extensions
export module B;
import A [[tag /* ; */]];
//     ^ nothing
export int run() { return A(); }
//                        ^ list function
