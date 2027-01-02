// entry: cpp.hl.unmapped-extensions
struct import {}; import module;
//                       ^ def variable
auto f() { return module; }
//                ^ jump variable
