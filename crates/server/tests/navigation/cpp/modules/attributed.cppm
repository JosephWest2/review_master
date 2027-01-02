// entry: cpp.hl.unmapped-extensions
export module LongModuleName [[tag]];
//            ^ nothing
export import A [[vendor::tag]];
//            ^ nothing
export int other() { return A(); }
//                          ^ list function
