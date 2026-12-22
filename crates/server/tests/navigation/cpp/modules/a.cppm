// entry: cpp.hl.unmapped-extensions
export module A;
//     ^ nothing
//            ^ nothing
export int A() { return 3; }
//         ^ def function
struct module {};
//     ^ def module-type
