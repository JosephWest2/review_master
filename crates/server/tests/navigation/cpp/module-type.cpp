// entry: cpp.hl.unmapped-extensions
struct module {};
module *pointer;
//      ^ def pointer
bool empty() { return pointer == nullptr; }
//                    ^ jump pointer
