// entry: cpp.hl.unmapped-extensions
struct module {}; module import;
//                       ^ def variable
auto f() { return import; }
//                ^ jump variable
