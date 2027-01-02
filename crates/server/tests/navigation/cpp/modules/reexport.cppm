// entry: cpp.hl.unmapped-extensions
export module LongerModuleName;
//            ^ nothing
export import A;
//     ^ nothing
export int call() { return A(); }
//                         ^ list function
export /* comment */ import AnotherLongName;
//                          ^ nothing
