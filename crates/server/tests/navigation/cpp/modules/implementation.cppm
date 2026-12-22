// entry: cpp.hl.unmapped-extensions
module B;
//     ^ nothing
int use() { return B(); }
//                 ^ nothing
#if ENABLED
import conditional;
#endif
int call() { return conditional(); }
//                  ^ nothing
